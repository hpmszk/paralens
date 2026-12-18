#!/usr/bin/env python3
"""DNS as code for paralens.ai on Namecheap BasicDNS.

    scripts/dns.py status     nameservers, and Namecheap's host records if it serves the zone
    scripts/dns.py plan       difference between deploy/dns/<domain>.json and Namecheap
    scripts/dns.py apply      switch to Namecheap BasicDNS if needed, set every record, verify
    scripts/dns.py verify     ask the authoritative servers and public resolvers for every record
    scripts/dns.py rollback   point the domain back at the rollback nameservers in the zone file

Credentials (never printed): NAMECHEAP_API_USER, NAMECHEAP_API_KEY, and
optionally NAMECHEAP_USERNAME (defaults to the API user). They are read from
the environment or from .env.

Namecheap only accepts calls from whitelisted IPv4 addresses, so calls go out
from the VM by default (NAMECHEAP_VIA=vmae, NAMECHEAP_CLIENT_IP=129.225.114.72):
the request body travels over ssh stdin, so the key never appears in a
command line. NAMECHEAP_VIA= (empty) calls directly from this machine.
NAMECHEAP_SANDBOX=1 uses the sandbox endpoint.

Standard library only.
"""

from __future__ import annotations

import json
import re
import os
import subprocess
import sys
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROD = "https://api.namecheap.com/xml.response"
SANDBOX = "https://api.sandbox.namecheap.com/xml.response"
NAMECHEAP_NS = ["dns1.registrar-servers.com", "dns2.registrar-servers.com"]
PUBLIC_RESOLVERS = ["1.1.1.1", "8.8.8.8"]
NOT_ON_OUR_DNS = "2030288"


class ApiError(Exception):
    def __init__(self, errors: list[tuple[str, str]]):
        self.errors = errors
        super().__init__("; ".join(f"{n}: {m}" for n, m in errors))

    def has(self, number: str) -> bool:
        return any(n == number for n, _ in self.errors)


def load_env() -> None:
    env = ROOT / ".env"
    if not env.exists():
        return
    for line in env.read_text().splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        os.environ.setdefault(k.strip(), v.strip().strip('"').strip("'"))


def zone_file(domain: str | None) -> dict:
    files = sorted((ROOT / "deploy" / "dns").glob("*.json"))
    if domain:
        files = [f for f in files if f.stem == domain]
    if len(files) != 1:
        sys.exit(f"expected one zone file in deploy/dns/, found {[f.name for f in files]}")
    zone = json.loads(files[0].read_text())
    for r in zone["records"]:
        if r["type"] not in {"A", "AAAA", "CAA", "CNAME", "MX", "TXT", "NS", "ALIAS"}:
            sys.exit(f"unsupported record type {r['type']}")
        if r["type"] == "MX" and "pref" not in r:
            sys.exit(f"MX {r['host']} needs pref")
    return zone


def split_domain(domain: str) -> tuple[str, str]:
    sld, _, tld = domain.partition(".")
    return sld, tld


class Namecheap:
    def __init__(self) -> None:
        self.user = os.environ.get("NAMECHEAP_API_USER", "")
        self.key = os.environ.get("NAMECHEAP_API_KEY", "")
        if not self.user or not self.key:
            sys.exit("set NAMECHEAP_API_USER and NAMECHEAP_API_KEY (in .env)")
        self.username = os.environ.get("NAMECHEAP_USERNAME", self.user)
        self.via = os.environ.get("NAMECHEAP_VIA", "vmae")
        self.client_ip = os.environ.get("NAMECHEAP_CLIENT_IP", "129.225.114.72")
        self.url = SANDBOX if os.environ.get("NAMECHEAP_SANDBOX") == "1" else PROD

    def body(self, command: str, params: dict[str, str]) -> bytes:
        base = {
            "ApiUser": self.user,
            "ApiKey": self.key,
            "UserName": self.username,
            "ClientIp": self.client_ip,
            "Command": command,
        }
        return urllib.parse.urlencode({**base, **params}).encode()

    def call(self, command: str, params: dict[str, str]) -> ET.Element:
        data = self.body(command, params)
        if self.via:
            out = subprocess.run(
                [
                    "ssh",
                    self.via,
                    "curl -sS -m 90 -H 'Content-Type: application/x-www-form-urlencoded' "
                    f"--data-binary @- {self.url}",
                ],
                input=data,
                capture_output=True,
                check=False,
            )
            if out.returncode != 0:
                sys.exit(f"transport via {self.via} failed (exit {out.returncode})")
            text = out.stdout
        else:
            req = urllib.request.Request(
                self.url,
                data=data,
                headers={"Content-Type": "application/x-www-form-urlencoded"},
            )
            with urllib.request.urlopen(req, timeout=90) as resp:
                text = resp.read()
        return parse(text)


def strip_ns(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def parse(text: bytes) -> ET.Element:
    """The ApiResponse root, or ApiError."""
    try:
        root = ET.fromstring(text)
    except ET.ParseError:
        sys.exit("Namecheap returned something that is not XML")
    for el in root.iter():
        el.tag = strip_ns(el.tag)
    if root.get("Status") != "OK":
        errors = [(e.get("Number", "?"), (e.text or "").strip()) for e in root.iter("Error")]
        raise ApiError(errors or [("?", "unknown error")])
    return root


def norm_value(rtype: str, value: str) -> str:
    v = value.strip()
    if rtype in {"CNAME", "MX", "NS", "ALIAS"}:
        v = v.rstrip(".").lower()
    if rtype == "CAA":
        v = " ".join(v.split()).lower()
    return v


def key(r: dict) -> tuple:
    return (
        r["host"].lower(),
        r["type"],
        norm_value(r["type"], r["value"]),
        int(r["pref"]) if r["type"] == "MX" else None,
    )


def get_hosts(nc: Namecheap, domain: str) -> tuple[bool, list[dict]]:
    sld, tld = split_domain(domain)
    root = nc.call("namecheap.domains.dns.getHosts", {"SLD": sld, "TLD": tld})
    res = next(root.iter("DomainDNSGetHostsResult"))
    hosts = [
        {
            "host": h.get("Name", ""),
            "type": h.get("Type", ""),
            "value": h.get("Address", ""),
            "pref": int(h.get("MXPref") or 10),
            "ttl": h.get("TTL"),
        }
        # The docs show <Host>; the live API sends <host>.
        for h in res
        if h.tag.lower() == "host"
    ]
    return res.get("IsUsingOurDNS") == "true", hosts


def set_hosts_params(zone: dict) -> dict[str, str]:
    sld, tld = split_domain(zone["domain"])
    params = {"SLD": sld, "TLD": tld}
    if any(r["type"] == "MX" for r in zone["records"]):
        params["EmailType"] = zone.get("email_type", "MX")
    for i, r in enumerate(zone["records"], start=1):
        params[f"HostName{i}"] = r["host"]
        params[f"RecordType{i}"] = r["type"]
        params[f"Address{i}"] = r["value"]
        params[f"TTL{i}"] = str(r.get("ttl", zone.get("ttl", 1800)))
        if r["type"] == "MX":
            params[f"MXPref{i}"] = str(r["pref"])
    return params


def diff(desired: list[dict], current: list[dict]) -> tuple[list, list]:
    want = {key(r) for r in desired}
    have = {key(r) for r in current}
    return sorted(want - have, key=str), sorted(have - want, key=str)


def show(label: str, rows: list) -> None:
    for host, rtype, value, pref in rows:
        p = f" {pref}" if pref is not None else ""
        print(f"  {label} {rtype:<5} {host:<20}{p} {value[:70]}")


def dig(server: str, rtype: str, fqdn: str) -> list[str]:
    out = subprocess.run(
        ["dig", "+short", "+time=3", "+tries=2", f"@{server}", rtype, fqdn],
        capture_output=True,
        text=True,
        check=False,
    )
    return [l.strip() for l in out.stdout.splitlines() if l.strip()]


def answer_matches(r: dict, answers: list[str]) -> bool:
    want = norm_value(r["type"], r["value"])
    for a in answers:
        if r["type"] == "TXT":
            # dig prints long TXT values as several quoted strings.
            got = "".join(re.findall(r'"((?:[^"\\]|\\.)*)"', a)) or a
            if got == want:
                return True
        elif r["type"] == "MX":
            pref, _, host = a.partition(" ")
            if pref == str(r["pref"]) and host.rstrip(".").lower() == want:
                return True
        elif r["type"] == "CAA":
            if " ".join(a.split()).lower() == want:
                return True
        elif norm_value(r["type"], a) == want:
            return True
    return False


def verify(zone: dict, servers: list[str], quiet: bool = False) -> bool:
    ok = True
    for r in zone["records"]:
        fqdn = zone["domain"] if r["host"] == "@" else f"{r['host']}.{zone['domain']}"
        for s in servers:
            good = answer_matches(r, dig(s, r["type"], fqdn))
            ok &= good
            if not quiet or not good:
                print(f"  {'ok ' if good else 'BAD'} @{s:<26} {r['type']:<5} {fqdn}")
    return ok


def nameservers(domain: str) -> list[str]:
    return sorted(n.rstrip(".").lower() for n in dig("1.1.1.1", "NS", domain))


def cmd_status(zone: dict) -> None:
    print("public NS:", ", ".join(nameservers(zone["domain"])) or "(none)")
    nc = Namecheap()
    try:
        ours, hosts = get_hosts(nc, zone["domain"])
    except ApiError as e:
        if e.has(NOT_ON_OUR_DNS):
            print("Namecheap: not serving this zone yet (custom nameservers)")
            return
        raise
    print(f"Namecheap BasicDNS: {ours}, {len(hosts)} records")
    for h in hosts:
        print(f"  {h['type']:<5} {h['host']:<20} {h['value'][:70]}")


def cmd_plan(zone: dict) -> None:
    nc = Namecheap()
    try:
        ours, hosts = get_hosts(nc, zone["domain"])
    except ApiError as e:
        if not e.has(NOT_ON_OUR_DNS):
            raise
        ours, hosts = False, []
    if not ours:
        print("will switch the domain to Namecheap BasicDNS (setDefault)")
    add, remove = diff(zone["records"], hosts)
    show("+", add)
    show("-", remove)
    if not add and not remove:
        print("records already match")


def cmd_apply(zone: dict) -> None:
    nc = Namecheap()
    sld, tld = split_domain(zone["domain"])
    params = set_hosts_params(zone)
    try:
        ours, _ = get_hosts(nc, zone["domain"])
    except ApiError as e:
        if not e.has(NOT_ON_OUR_DNS):
            raise
        ours = False
    if not ours:
        # Stage the records first where Namecheap allows it, so the switch has
        # no window without mail records.
        try:
            nc.call("namecheap.domains.dns.setHosts", params)
            print("records staged")
        except ApiError as e:
            print(f"staging refused ({e}); records follow the switch")
        nc.call("namecheap.domains.dns.setDefault", {"SLD": sld, "TLD": tld})
        print("switched to Namecheap BasicDNS")
    nc.call("namecheap.domains.dns.setHosts", params)
    print(f"set {len(zone['records'])} records")
    _, hosts = get_hosts(nc, zone["domain"])
    add, remove = diff(zone["records"], hosts)
    if add or remove:
        show("missing", add)
        show("extra", remove)
        sys.exit("Namecheap's records differ from the zone file")
    print("Namecheap holds exactly the zone file")
    for attempt in range(20):
        if verify(zone, NAMECHEAP_NS[:1], quiet=True):
            print(f"authoritative servers answer every record ({NAMECHEAP_NS[0]})")
            break
        time.sleep(15)
    else:
        sys.exit("authoritative servers do not answer every record yet; rerun `verify`")


def cmd_verify(zone: dict) -> None:
    print("public NS:", ", ".join(nameservers(zone["domain"])))
    ok = verify(zone, NAMECHEAP_NS[:1] + PUBLIC_RESOLVERS)
    sys.exit(0 if ok else 1)


def cmd_rollback(zone: dict) -> None:
    nc = Namecheap()
    sld, tld = split_domain(zone["domain"])
    ns = ",".join(zone["rollback_nameservers"])
    nc.call("namecheap.domains.dns.setCustom", {"SLD": sld, "TLD": tld, "Nameservers": ns})
    print(f"nameservers set back to {ns}")


def main() -> None:
    load_env()
    if len(sys.argv) < 2 or sys.argv[1] not in {"status", "plan", "apply", "verify", "rollback"}:
        sys.exit(__doc__)
    zone = zone_file(sys.argv[2] if len(sys.argv) > 2 else None)
    try:
        {
            "status": cmd_status,
            "plan": cmd_plan,
            "apply": cmd_apply,
            "verify": cmd_verify,
            "rollback": cmd_rollback,
        }[sys.argv[1]](zone)
    except ApiError as e:
        sys.exit(f"Namecheap API error: {e}")


if __name__ == "__main__":
    main()

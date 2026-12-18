#!/usr/bin/env python3
"""Generate the Grafana dashboards in grafana/dashboards/ (run after editing)."""
import json
from pathlib import Path

OUT = Path(__file__).parent / "grafana" / "dashboards"
DS = {"type": "prometheus", "uid": "vm"}


class Board:
    def __init__(self, uid, title, links=()):
        self.uid, self.title, self.panels, self.y, self.links = uid, title, [], 0, list(links)
        self.next_id = 1

    def _add(self, p, w, h, x=None):
        p.update(id=self.next_id, datasource=DS)
        self.next_id += 1
        if x is None:
            x = getattr(self, "_x", 0)
            if x + w > 24:
                self.y += getattr(self, "_rowh", h)
                x = 0
        p["gridPos"] = {"x": x, "y": self.y, "w": w, "h": h}
        self._x, self._rowh = x + w, h
        if self._x >= 24:
            self.y += h
            self._x = 0
        self.panels.append(p)

    def row(self, title):
        if getattr(self, "_x", 0):
            self.y += self._rowh
            self._x = 0
        self.panels.append({"type": "row", "title": title, "id": self.next_id, "collapsed": False,
                            "gridPos": {"x": 0, "y": self.y, "w": 24, "h": 1}, "panels": []})
        self.next_id += 1
        self.y += 1

    def stat(self, title, expr, unit="short", w=4, desc="", decimals=None, thresholds=None):
        fd = {"unit": unit, "color": {"mode": "thresholds"},
              "thresholds": {"mode": "absolute", "steps": thresholds or [{"color": "blue", "value": None}]}}
        if decimals is not None:
            fd["decimals"] = decimals
        self._add({"type": "stat", "title": title, "description": desc,
                   "targets": [{"refId": "A", "expr": expr if "up{" in expr or "or vector" in expr else f"({expr}) or vector(0)", "instant": True}],
                   "options": {"reduceOptions": {"calcs": ["lastNotNull"]}, "colorMode": "value",
                               "graphMode": "none", "textMode": "value"},
                   "fieldConfig": {"defaults": fd, "overrides": []}}, w, 4)

    def ts(self, title, targets, unit="short", w=12, h=8, stack=False, desc=""):
        self._add({"type": "timeseries", "title": title, "description": desc,
                   "targets": [{"refId": chr(65 + i), "expr": e, "legendFormat": l}
                               for i, (e, l) in enumerate(targets)],
                   "options": {"legend": {"displayMode": "table", "placement": "right",
                                          "calcs": ["sum"] if unit in ("short",) else ["mean", "max"]},
                               "tooltip": {"mode": "multi", "sort": "desc"}},
                   "fieldConfig": {"defaults": {"unit": unit, "custom": {
                       "lineWidth": 1, "fillOpacity": 25 if stack else 8,
                       "stacking": {"mode": "normal" if stack else "none"},
                       "showPoints": "never"}}, "overrides": []}}, w, h)

    def table(self, title, expr, label, w=12, h=8, desc=""):
        self._add({"type": "table", "title": title, "description": desc,
                   "targets": [{"refId": "A", "expr": expr, "instant": True, "format": "table"}],
                   "transformations": [{"id": "organize", "options": {
                       "excludeByName": {"Time": True},
                       "renameByName": {label: label.capitalize(), "Value": "Requests"}}}],
                   "options": {"sortBy": [{"displayName": "Requests", "desc": True}]},
                   "fieldConfig": {"defaults": {}, "overrides": []}}, w, h)

    def write(self, refresh="1m", time_from="now-24h"):
        doc = {"uid": self.uid, "title": self.title, "tags": ["paralens"], "timezone": "utc",
               "schemaVersion": 39, "version": 1, "editable": False, "refresh": refresh,
               "time": {"from": time_from, "to": "now"}, "panels": self.panels,
               "links": [{"title": t, "type": "link", "url": u} for t, u in self.links],
               "templating": {"list": []}, "annotations": {"list": []}}
        (OUT / f"{self.uid}.json").write_text(json.dumps(doc, indent=1) + "\n")


R = "$__range"
usdc = "/ 1e6"

o = Board("paralens-overview", "ParaLens — agent traffic & revenue",
          links=[("Server", "/d/paralens-server"), ("API", "https://api.paralens.ai/")])
o.row("Last selected range")
o.stat("API up", 'max(up{job="paralens-api"})', w=3,
       thresholds=[{"color": "red", "value": None}, {"color": "green", "value": 1}])
o.stat("Requests", f"sum(increase(paralens_http_requests_total[{R}]))", w=3)
o.stat("Unique clients today", "max(paralens_unique_clients_today)", w=3,
       desc="Distinct client IPs this UTC day, counted from per-day keyed hashes; no address is stored.")
o.stat("Agent requests", f'sum(increase(paralens_client_requests_total{{client=~"claude|openai|cursor|perplexity|google|mcp-client|x402-client|agent-framework"}}[{R}]))', w=3,
       desc="Requests whose User-Agent names an AI product, an MCP client, an x402 client or an agent framework.")
o.stat("Payment challenges (402)", f'sum(increase(paralens_client_requests_total{{class="402"}}[{R}]))', w=3)
o.stat("Paid calls", f'sum(increase(paralens_x402_settlements_total{{outcome="settled"}}[{R}]))', w=3)
o.stat("Revenue", f"sum(increase(paralens_x402_revenue_atomic_total[{R}])) {usdc}", unit="currencyUSD", w=3, decimals=3,
       desc="USDC settled through x402 (6 decimals).")
o.stat("Server errors", f'sum(increase(paralens_client_requests_total{{class="5xx"}}[{R}]))', w=3,
       thresholds=[{"color": "green", "value": None}, {"color": "red", "value": 1}])

o.row("Who is calling")
o.ts("Requests by client family", [('sum by (client) (increase(paralens_client_requests_total[$__interval]))', "{{client}}")], stack=True,
     desc="Client family from the User-Agent, sorted into a fixed list.")
o.table("Top client families", f"sort_desc(sum by (client) (increase(paralens_client_requests_total[{R}])))", "client")
o.ts("MCP calls by tool and client", [('sum by (tool, client) (increase(paralens_mcp_requests_total{method="tools/call"}[$__interval]))', "{{tool}} · {{client}}")], stack=True)
o.ts("MCP requests by method", [('sum by (method) (increase(paralens_mcp_requests_total[$__interval]))', "{{method}}")], stack=True)

o.row("What they call")
o.table("Top routes", f"sort_desc(sum by (route) (increase(paralens_http_requests_total[{R}])))", "route")
o.ts("Responses by status class", [('sum by (class) (increase(paralens_client_requests_total[$__interval]))', "{{class}}")], stack=True)
o.ts("Latency p50 / p95 by route", [
    ('histogram_quantile(0.95, sum by (le, route) (rate(paralens_http_request_duration_seconds_bucket[5m])))', "p95 {{route}}"),
    ('histogram_quantile(0.50, sum by (le, route) (rate(paralens_http_request_duration_seconds_bucket[5m])))', "p50 {{route}}")], unit="s", w=24)

o.row("Payments (x402)")
o.ts("Paid-route funnel", [
    ('sum(increase(paralens_x402_requests_total{paid="false"}[$__interval]))', "asked without payment (402)"),
    ('sum(increase(paralens_x402_requests_total{paid="true"}[$__interval]))', "sent a payment"),
    ('sum(increase(paralens_x402_settlements_total{outcome="settled"}[$__interval]))', "settled")])
o.ts("Revenue by product (USDC)", [(f'sum by (product) (increase(paralens_x402_revenue_atomic_total[$__interval])) {usdc}', "{{product}}")], unit="currencyUSD", stack=True)
o.ts("Payment problems", [
    ('sum by (reason) (increase(paralens_x402_rejected_total[$__interval]))', "rejected: {{reason}}"),
    ('sum by (product) (increase(paralens_x402_not_charged_total[$__interval]))', "not charged (handler failed): {{product}}"),
    ('sum by (call) (increase(paralens_x402_facilitator_errors_total[$__interval]))', "facilitator error: {{call}}")])
o.ts("Settlement outcomes", [('sum by (outcome, network) (increase(paralens_x402_settlements_total[$__interval]))', "{{outcome}} · {{network}}")], stack=True)

o.row("Public sites (Caddy)")
o.ts("Requests by host", [('sum by (host) (rate(caddy_http_requests_total[5m]))', "{{host}}")], unit="reqps")
o.ts("Responses by host and code", [('sum by (host, code) (rate(caddy_http_request_duration_seconds_count[5m]))', "{{host}} {{code}}")], unit="reqps")
o.write()

s = Board("paralens-server", "ParaLens — server & containers",
          links=[("Agent traffic", "/d/paralens-overview")])
s.row("VM (vmae-micro)")
s.stat("Uptime", 'time() - max(node_boot_time_seconds)', unit="s", w=4)
s.stat("CPU busy", '100 * (1 - avg(rate(node_cpu_seconds_total{mode="idle"}[5m])))', unit="percent", w=4, decimals=0,
       thresholds=[{"color": "green", "value": None}, {"color": "orange", "value": 70}, {"color": "red", "value": 90}])
s.stat("Memory used", '100 * (1 - max(node_memory_MemAvailable_bytes) / max(node_memory_MemTotal_bytes))', unit="percent", w=4, decimals=0,
       thresholds=[{"color": "green", "value": None}, {"color": "orange", "value": 80}, {"color": "red", "value": 92}])
s.stat("Swap used", 'max(node_memory_SwapTotal_bytes - node_memory_SwapFree_bytes)', unit="bytes", w=4)
s.stat("Disk used /", '100 * (1 - max(node_filesystem_avail_bytes{mountpoint="/"}) / max(node_filesystem_size_bytes{mountpoint="/"}))', unit="percent", w=4, decimals=0,
       thresholds=[{"color": "green", "value": None}, {"color": "orange", "value": 75}, {"color": "red", "value": 90}])
s.stat("Load (1m)", "max(node_load1)", w=4, decimals=2)
s.ts("CPU by mode", [('sum by (mode) (rate(node_cpu_seconds_total{mode!="idle"}[5m]))', "{{mode}}")], unit="percentunit", stack=True)
s.ts("Memory", [
    ("max(node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes)", "used"),
    ("max(node_memory_MemAvailable_bytes)", "available"),
    ("max(node_memory_SwapTotal_bytes - node_memory_SwapFree_bytes)", "swap used")], unit="bytes")
s.ts("Network", [
    ('sum(rate(node_network_receive_bytes_total{device!~"lo|veth.*|docker.*|br-.*"}[5m]))', "in"),
    ('sum(rate(node_network_transmit_bytes_total{device!~"lo|veth.*|docker.*|br-.*"}[5m]))', "out")], unit="Bps")
s.ts("Disk I/O", [
    ("sum(rate(node_disk_read_bytes_total[5m]))", "read"),
    ("sum(rate(node_disk_written_bytes_total[5m]))", "write")], unit="Bps")
s.ts("Memory pressure (stall)", [("rate(node_pressure_memory_waiting_seconds_total[5m])", "waiting"),
                                 ("rate(node_pressure_cpu_waiting_seconds_total[5m])", "cpu waiting")], unit="percentunit")
s.ts("Swap activity", [("rate(node_vmstat_pswpin[5m])", "pages in"), ("rate(node_vmstat_pswpout[5m])", "pages out")])

s.row("Containers")
s.ts("Container memory", [('max by (name) (container_memory_working_set_bytes{name!=""})', "{{name}}")], unit="bytes")
s.ts("Container CPU", [('sum by (name) (rate(container_cpu_usage_seconds_total{name!=""}[5m]))', "{{name}}")], unit="percentunit")
s.ts("Container memory vs limit", [('max by (name) (container_memory_working_set_bytes{name!=""}) / max by (name) (container_spec_memory_limit_bytes{name!=""} > 0)', "{{name}}")], unit="percentunit")
s.ts("Container network", [('sum by (name) (rate(container_network_receive_bytes_total{name!=""}[5m]))', "in {{name}}")], unit="Bps")

s.row("Pipeline health")
s.stat("Scrape targets up", 'sum(up)', w=6)
s.stat("Scrape targets down", 'count(up == 0) or vector(0)', w=6,
       thresholds=[{"color": "green", "value": None}, {"color": "red", "value": 1}])
s.stat("API restarts", f'changes(max(container_start_time_seconds{{name="paralens-api-1"}})[{R}:1m]) or vector(0)', w=6)
s.stat("Stored series", "max(vm_cache_entries{type=\"storage/hour_metric_ids\"})", w=6)
s.ts("Targets up", [("up", "{{job}}")])
s.ts("Transaction analysis time per minute", [("sum by (chain) (rate(paralens_tx_analysis_seconds_total[5m])) * 60", "chain {{chain}}")], unit="s")
s.write()
print("wrote", sorted(p.name for p in OUT.iterdir()))

#!/usr/bin/env node
/**
 * Download Ethereum mainnet labels from https://eth-labels.com (eth-labels project).
 *
 * API docs: https://eth-labels.com/swagger
 * Source:   https://github.com/dawsbot/eth-labels
 *
 * Usage: node config/fetch_eth_labels.js
 */

const fs = require('fs');
const path = require('path');
const https = require('https');

const API_BASE = 'https://eth-labels.com';
const CHAIN_ID = 1;
const OUT_DIR = path.join(__dirname, 'eth_labels');

function fetchJson(url) {
    return new Promise((resolve, reject) => {
        https
            .get(url, (res) => {
                if (res.statusCode !== 200) {
                    reject(new Error(`HTTP ${res.statusCode} for ${url}`));
                    res.resume();
                    return;
                }
                const chunks = [];
                res.on('data', (chunk) => chunks.push(chunk));
                res.on('end', () => {
                    try {
                        resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
                    } catch (err) {
                        reject(err);
                    }
                });
            })
            .on('error', reject);
    });
}

async function main() {
    fs.mkdirSync(OUT_DIR, { recursive: true });

    console.log('Fetching eth-labels Ethereum mainnet accounts...');
    const accounts = await fetchJson(`${API_BASE}/accounts?chainId=${CHAIN_ID}`);
    console.log(`  accounts: ${accounts.length}`);

    console.log('Fetching eth-labels Ethereum mainnet tokens...');
    const tokens = await fetchJson(`${API_BASE}/tokens?chainId=${CHAIN_ID}`);
    console.log(`  tokens: ${tokens.length}`);

    console.log('Fetching label taxonomy...');
    const labels = await fetchJson(`${API_BASE}/labels`);
    console.log(`  label slugs: ${labels.length}`);

    const manifest = {
        fetched_at: new Date().toISOString(),
        api_base: API_BASE,
        chain_id: CHAIN_ID,
        source: 'https://github.com/dawsbot/eth-labels',
        counts: {
            accounts: accounts.length,
            tokens: tokens.length,
            labels: labels.length,
        },
    };

    fs.writeFileSync(path.join(OUT_DIR, 'manifest.json'), JSON.stringify(manifest, null, 2));
    fs.writeFileSync(path.join(OUT_DIR, 'ethereum_accounts.json'), JSON.stringify(accounts));
    fs.writeFileSync(path.join(OUT_DIR, 'ethereum_tokens.json'), JSON.stringify(tokens));
    fs.writeFileSync(path.join(OUT_DIR, 'label_slugs.json'), JSON.stringify(labels, null, 2));

    console.log(`Wrote cache to ${OUT_DIR}/`);
}

main().catch((err) => {
    console.error(err);
    process.exit(1);
});

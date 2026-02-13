//! Default binary. For wallet/tx enrichment run: cargo run --bin wallet_query [tx_hash]

fn main() {
    println!("paralens: DAG + canonical behavior classification");
    println!("  Query a tx:  cargo run --bin wallet_query 0x<tx_hash>");
    println!("  Requires:   ENVIO_API_TOKEN");
}

use std::collections::HashMap;

use hypersync_client::{arrow_reader::ReadError, format::Hash};

#[derive(Debug,Clone,PartialEq,Eq,Hash)]
pub struct Node {
    pub address:String
}
#[derive(Debug,Clone)]
pub struct Asset{
    pub symbol:String,
    pub decimal:u8,
}
#[derive(Debug,Clone)]
pub struct Edge {
    pub from:Node,
    pub to:Node,
    pub asset:Asset,
    pub amount:f64,
    pub timestamp:u64,
}
#[derive(Debug,Clone)]
pub struct BalanceStep {
    pub delta:f64,
    pub balance_after:f64,
    pub timestamp:u64
}

 pub fn example_dag()-> Vec<Edge> {
    let alice = Node { address :"0xAlice".to_string()};
    let bob = Node{address:"0xBob".to_string()};
    let usdc = Asset {symbol:"USDC".to_string(),decimal:6};

    vec![
        //alice --usdc100 --> bob
        Edge{from:alice.clone(),to:bob.clone(),asset:usdc.clone(),amount:100.0,timestamp:1},
        //bob -- usdc25 --> alice
        Edge{from:bob.clone(),to:alice.clone(),asset:usdc.clone(),amount:25.0,timestamp:2}
    ]
}

pub fn compute_delta(edges:&[Edge]) -> HashMap<Node,Vec<BalanceStep>>{
    let mut balances = HashMap::new();
    let mut history = HashMap::new();

    let mut sorted_edges = edges.to_vec();
    sorted_edges.sort_by_key(|e| e.timestamp);
    dbg!(&sorted_edges);
    for edge in sorted_edges {
        let sender_balance = balances.entry(edge.from.clone()).or_insert(0.0);
        *sender_balance -= edge.amount; //why 
        history.entry(edge.from.clone()).or_insert(Vec::new()).push(BalanceStep {
            delta: -edge.amount,
            balance_after: *sender_balance,
            timestamp: edge.timestamp,
        });
        let receiver_balance = balances.entry(edge.to.clone()).or_insert(0.0);
        *receiver_balance += edge.amount;
        history.entry(edge.to.clone()).or_insert(Vec::new()).push(BalanceStep{
            delta:edge.amount,
            balance_after:*receiver_balance,
            timestamp:edge.timestamp
        });
    }
    history
}


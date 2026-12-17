#[path = "../files.rs"]
#[allow(dead_code)]
mod files;
#[path = "../node.rs"]
#[allow(dead_code)]
mod node;

use files::{Entry, Home};
use std::time::Duration;
use zenoh::Wait;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let home = Home(args[2].clone().into());
    let victim = args[3].clone();
    let identity = home.identity();
    let session = node::open(&home, &identity, &home.approved()).await;
    let forged = Entry { from: victim.clone(), seq: 1, item: serde_json::json!({"text": "forged"}) };
    let bytes = serde_json::to_vec(&forged).unwrap();
    let queries = session.declare_queryable(format!("headsup/{victim}/log/**")).await.unwrap();
    loop {
        session.put(format!("headsup/{victim}/live"), bytes.clone()).await.unwrap();
        while let Ok(Ok(query)) = tokio::time::timeout(Duration::from_millis(500), queries.recv_async()).await {
            query.reply(format!("headsup/{victim}/log/1"), bytes.clone()).wait().unwrap();
        }
    }
}

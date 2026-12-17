mod files;
mod node;
mod supervisor;

use files::Home;
use std::io::Read;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--home") {
        usage();
    }
    let home = Home(PathBuf::from(args.next().unwrap_or_else(|| usage())));
    let command = args.next().unwrap_or_else(|| usage());
    let identity = home.identity();
    match command.as_str() {
        "id" => println!("{}", identity.id),
        "approve" => home.approve(&args.next().unwrap_or_else(|| usage())),
        "publish" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).unwrap();
            let item: serde_json::Value = serde_json::from_str(&text).expect("stdin is not JSON");
            assert!(item.is_object(), "item must be a JSON object");
            home.publish(&identity.id, item);
        }
        "run" => supervisor::run(home),
        "session" => tokio::runtime::Runtime::new().unwrap().block_on(node::run(home, identity)),
        _ => usage(),
    }
}

fn usage() -> ! {
    eprintln!("usage: node --home DIR id | approve DEVICE_ID | publish < item.json | run");
    std::process::exit(2)
}

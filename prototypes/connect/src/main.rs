mod channel;
mod discovery;
mod events;
mod identity;
mod log;
mod node;

use std::io::Read;
use std::path::PathBuf;
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (home, command) = match args.as_slice() {
        [flag, home, rest @ ..] if flag == "--home" && !rest.is_empty() => (PathBuf::from(home), rest),
        _ => usage(),
    };
    std::fs::create_dir_all(home.join("peers")).expect("cannot create the home folder");

    match command {
        [c] if c == "id" => println!("{}", identity::load_or_create(&home).id),
        [c, device] if c == "approve" => node::approve(&home, device),
        [c] if c == "publish" => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input).expect("cannot read stdin");
            let item: serde_json::Value = serde_json::from_str(&input).unwrap_or_else(|error| {
                eprintln!("the item is not JSON: {error}");
                exit(1)
            });
            let id = identity::load_or_create(&home).id;
            match log::publish(&home, &id, item) {
                Ok(seq) => println!("{seq}"),
                Err(error) => {
                    eprintln!("not published: {error}");
                    exit(1)
                }
            }
        }
        [c] if c == "run" => node::run(&home),
        _ => usage(),
    }
}

fn usage() -> ! {
    eprintln!("usage: node --home DIR (id | approve DEVICE_ID | publish < item.json | run)");
    exit(2)
}

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::channel;

pub struct Identity {
    pub id: String,
    pub private_key: Vec<u8>,
}

pub fn load_or_create(path: &Path) -> Identity {
    if !path.exists() {
        let keypair = channel::generate_keypair();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .expect("cannot create the identity file");
        file.write_all(&keypair.private).unwrap();
        file.write_all(&keypair.public).unwrap();
        file.sync_all().unwrap();
    }
    let bytes = fs::read(path).expect("cannot read the identity file");
    assert_eq!(bytes.len(), 64, "{} is damaged", path.display());
    Identity {
        id: hex(&bytes[32..]),
        private_key: bytes[..32].to_vec(),
    }
}

pub fn is_id(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

use rcgen::{CertificateParams, DistinguishedName, DnType, Issuer, KeyPair, PKCS_ED25519, PublicKeyData, SignatureAlgorithm};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};


struct DevicePublicKey(Vec<u8>);

impl PublicKeyData for DevicePublicKey {
    fn der_bytes(&self) -> &[u8] {
        &self.0
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ED25519
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub from: String,
    pub seq: u64,
    pub item: Value,
}

pub struct Home(pub PathBuf);

pub struct Identity {
    pub id: String,
    pub key_pem: String,
    pub cert_pem: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn subject(id: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, id);
    name
}

fn cert_params(id: &str) -> CertificateParams {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name = subject(id);
    params
}

impl Home {
    pub fn identity(&self) -> Identity {
        let key_path = self.0.join("key.pem");
        let cert_path = self.0.join("cert.pem");
        if let (Ok(key_pem), Ok(cert_pem)) = (fs::read_to_string(&key_path), fs::read_to_string(&cert_path)) {
            let key = KeyPair::from_pem(&key_pem).expect("key.pem is damaged");
            return Identity { id: hex(&key.public_key_raw()), key_pem, cert_pem };
        }
        fs::create_dir_all(&self.0).unwrap();
        let key = KeyPair::generate_for(&PKCS_ED25519).unwrap();
        let id = hex(&key.public_key_raw());
        let cert_pem = cert_params(&id).self_signed(&key).unwrap().pem();
        let key_pem = key.serialize_pem();
        fs::write(&key_path, &key_pem).unwrap();
        fs::write(&cert_path, &cert_pem).unwrap();
        Identity { id, key_pem, cert_pem }
    }

    pub fn trust_anchors(&self, approved: &HashSet<String>) -> String {
        let signer = KeyPair::generate_for(&PKCS_ED25519).unwrap();
        let params = cert_params("unused");
        let issuer = Issuer::from_params(&params, &signer);
        let mut out = String::new();
        for id in approved {
            let Some(raw) = unhex(id) else { continue };
            out += &cert_params(id).signed_by(&DevicePublicKey(raw), &issuer).unwrap().pem();
        }
        if out.is_empty() {
            out = params.self_signed(&signer).unwrap().pem();
        }
        out
    }

    pub fn approve(&self, id: &str) {
        assert!(unhex(id).is_some(), "not a device id");
        fs::create_dir_all(&self.0).unwrap();
        if self.approved().contains(id) {
            return;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(self.0.join("approved")).unwrap();
        writeln!(file, "{id}").unwrap();
    }

    pub fn approved(&self) -> HashSet<String> {
        let text = fs::read_to_string(self.0.join("approved")).unwrap_or_default();
        text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    pub fn publish(&self, own_id: &str, item: Value) -> u64 {
        fs::create_dir_all(&self.0).unwrap();
        let mut file = OpenOptions::new().create(true).read(true).append(true).open(self.0.join("log.jsonl")).unwrap();
        file.lock().unwrap();
        file.rewind().unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        let seq = last_seq(&parse(&text)) + 1;
        let entry = Entry { from: own_id.to_string(), seq, item };
        let mut line = serde_json::to_string(&entry).unwrap();
        line.push('\n');
        file.write_all(line.as_bytes()).unwrap();
        seq
    }

    pub fn own_entries_after(&self, after: u64) -> Vec<Entry> {
        read_complete(&self.0.join("log.jsonl")).into_iter().filter(|e| e.seq > after).collect()
    }

    pub fn own_last_seq(&self) -> u64 {
        last_seq(&read_complete(&self.0.join("log.jsonl")))
    }

    pub fn own_log_len(&self) -> u64 {
        fs::metadata(self.0.join("log.jsonl")).map(|m| m.len()).unwrap_or(0)
    }

    fn peer_path(&self, peer: &str) -> PathBuf {
        self.0.join("peers").join(format!("{peer}.jsonl"))
    }

    // A kill during an append can leave half a line. Cut it off, so the next append starts on a line boundary.
    pub fn peer_last_seq(&self, peer: &str) -> u64 {
        let Ok(mut file) = OpenOptions::new().read(true).write(true).open(self.peer_path(peer)) else {
            return 0;
        };
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        let whole = text.rfind('\n').map_or(0, |i| i + 1);
        if whole < text.len() {
            file.set_len(whole as u64).unwrap();
        }
        last_seq(&parse(&text[..whole]))
    }

    pub fn store_peer_entry(&self, peer: &str, entry: &Entry) {
        let path = self.peer_path(peer);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
        let mut line = serde_json::to_string(entry).unwrap();
        line.push('\n');
        file.write_all(line.as_bytes()).unwrap();
        file.sync_data().unwrap();
    }
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    (0..32).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()).collect()
}

fn read_complete(path: &Path) -> Vec<Entry> {
    let mut text = String::new();
    if let Ok(mut f) = File::open(path) {
        f.read_to_string(&mut text).unwrap();
    }
    let whole = text.rfind('\n').map_or(0, |i| i + 1);
    parse(&text[..whole])
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn last_seq(entries: &[Entry]) -> u64 {
    entries.last().map_or(0, |e| e.seq)
}

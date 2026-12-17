use std::error::Error;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use snow::{Builder, Keypair, StatelessTransportState};

use crate::identity::hex;

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"heads-up/0";
const MAX_RECORD: usize = 65535;
const TAG_LEN: usize = 16;
pub const MAX_MESSAGE: usize = MAX_RECORD - TAG_LEN;

pub struct Reader {
    stream: TcpStream,
    transport: Arc<StatelessTransportState>,
    nonce: u64,
    plain: Vec<u8>,
}

pub struct Writer {
    stream: TcpStream,
    transport: Arc<StatelessTransportState>,
    nonce: u64,
    cipher: Vec<u8>,
}

pub fn generate_keypair() -> Keypair {
    Builder::new(PARAMS.parse().unwrap()).generate_keypair().unwrap()
}

pub fn handshake(stream: &TcpStream, private_key: &[u8], initiator: bool) -> Result<(String, Reader, Writer)> {
    let builder = Builder::new(PARAMS.parse()?).local_private_key(private_key)?.prologue(PROLOGUE)?;
    let mut state = if initiator { builder.build_initiator()? } else { builder.build_responder()? };
    let mut stream_in = stream.try_clone()?;
    let mut stream_out = stream.try_clone()?;
    let mut buffer = vec![0u8; MAX_RECORD];

    while !state.is_handshake_finished() {
        if state.is_my_turn() {
            let len = state.write_message(&[], &mut buffer)?;
            write_record(&mut stream_out, &buffer[..len])?;
        } else {
            let record = read_record(&mut stream_in)?;
            state.read_message(&record, &mut buffer)?;
        }
    }

    let peer = hex(state.get_remote_static().ok_or("the peer sent no static key")?);
    let transport = Arc::new(state.into_stateless_transport_mode()?);
    let reader = Reader { stream: stream_in, transport: transport.clone(), nonce: 0, plain: buffer };
    let writer = Writer { stream: stream_out, transport, nonce: 0, cipher: vec![0u8; MAX_RECORD] };
    Ok((peer, reader, writer))
}

impl Writer {
    pub fn send(&mut self, message: &[u8]) -> Result<()> {
        if message.len() > MAX_MESSAGE {
            return Err("message too large".into());
        }
        let len = self.transport.write_message(self.nonce, message, &mut self.cipher)?;
        self.nonce += 1;
        write_record(&mut self.stream, &self.cipher[..len])
    }
}

impl Reader {
    pub fn receive(&mut self) -> Result<Vec<u8>> {
        let record = read_record(&mut self.stream)?;
        let len = self.transport.read_message(self.nonce, &record, &mut self.plain)?;
        self.nonce += 1;
        Ok(self.plain[..len].to_vec())
    }
}

fn write_record(stream: &mut TcpStream, record: &[u8]) -> Result<()> {
    let mut framed = (record.len() as u16).to_be_bytes().to_vec();
    framed.extend_from_slice(record);
    stream.write_all(&framed)?;
    Ok(())
}

fn read_record(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 2];
    stream.read_exact(&mut len)?;
    let mut record = vec![0u8; u16::from_be_bytes(len) as usize];
    stream.read_exact(&mut record)?;
    Ok(record)
}

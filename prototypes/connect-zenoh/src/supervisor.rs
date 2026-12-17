use crate::files::Home;
use std::collections::HashSet;
use std::net::{IpAddr, UdpSocket};
use std::process::{Child, Command};
use std::time::Duration;

fn outgoing_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("224.0.0.224:7446").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

fn start_session(home: &Home) -> Child {
    let program = std::env::current_exe().unwrap();
    Command::new(program).arg("--home").arg(&home.0).arg("session").spawn().unwrap()
}

pub fn run(home: Home) -> ! {
    let mut dying: Vec<Child> = Vec::new();
    loop {
        let approved: HashSet<String> = home.approved();
        let address = outgoing_address();
        let mut session = start_session(&home);
        while home.approved() == approved && outgoing_address() == address {
            std::thread::sleep(Duration::from_millis(250));
            dying.retain_mut(|child| child.try_wait().map_or(true, |status| status.is_none()));
            if let Some(status) = session.try_wait().unwrap() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
        session.kill().unwrap();
        dying.push(session);
    }
}

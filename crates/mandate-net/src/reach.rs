use std::fmt::Debug;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;

pub(crate) trait World: Debug + Send + Sync {
    fn resolve(&self, host: &str, within: Duration) -> io::Result<Vec<IpAddr>>;

    fn dial(&self, to: SocketAddr, within: Duration) -> io::Result<TcpStream>;
}

#[derive(Debug)]
pub(crate) struct System;

impl World for System {
    fn resolve(&self, _: &str, _: Duration) -> io::Result<Vec<IpAddr>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn dial(&self, _: SocketAddr, _: Duration) -> io::Result<TcpStream> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

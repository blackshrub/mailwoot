//! A connection to a mail service, private from the first byte or from `secure` on. One thread reads and writes it, and sleeps on it.
use std::io::{self, Error, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, Stream};

/// Says whether these certificates, in the form that goes over the net and the service's own one first, prove that this is the host.
pub type Trust = Box<dyn Fn(&[&[u8]], &str) -> bool + Send + Sync>;

/// No service needs longer for a word than this.
const PATIENCE: Duration = Duration::from_secs(60);
const KNOCK: Duration = Duration::from_secs(6);
/// A line longer than this is no mail service.
const LONGEST: usize = 64 << 20;

struct Asks(Trust, Arc<CryptoProvider>);

impl std::fmt::Debug for Asks {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Asks")
    }
}

impl ServerCertVerifier for Asks {
    fn verify_server_cert(&self, own: &CertificateDer, others: &[CertificateDer], name: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let all: Vec<&[u8]> = std::iter::once(own).chain(others).map(|one| &**one).collect();
        // A bridge on this computer makes its own certificate, and nobody can stand in between.
        if ["127.0.0.1", "::1", "localhost"].contains(&&*name.to_str()) || (self.0)(&all, &name.to_str()) { Ok(ServerCertVerified::assertion()) } else { Err(CertificateError::ApplicationVerificationFailure.into()) }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, signed, &self.1.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, signed, &self.1.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

/// One for all accounts, so that a service that was visited before lets us in faster.
pub fn config(trust: Trust) -> Arc<ClientConfig> {
    let with = Arc::new(rustls_graviola::default_provider());
    let config = ClientConfig::builder_with_provider(with.clone()).with_safe_default_protocol_versions().expect("the library has both versions");
    Arc::new(config.dangerous().with_custom_certificate_verifier(Arc::new(Asks(trust, with))).with_no_client_auth())
}

pub enum Woke {
    /// The service says something.
    Said,
    /// Somebody wrote into the pipe.
    Called,
    Late,
}

pub struct Wire {
    socket: TcpStream,
    tls: Option<ClientConnection>,
    /// What came and was not read yet, from `at` on.
    came: Vec<u8>,
    at: usize,
}

impl Wire {
    pub fn open(host: &str, port: u16) -> io::Result<Self> {
        let mut trouble = Error::new(ErrorKind::NotFound, "no address");
        for address in (host, port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&address, KNOCK) {
                Ok(socket) => {
                    socket.set_nodelay(true)?;
                    socket.set_read_timeout(Some(PATIENCE))?;
                    socket.set_write_timeout(Some(PATIENCE))?;
                    return Ok(Self { socket, tls: None, came: vec![], at: 0 });
                }
                Err(new) => trouble = new,
            }
        }
        Err(trouble)
    }

    /// From here on nobody else can read along. Nothing that came before counts, because anybody can have said it.
    pub fn secure(&mut self, host: &str, config: &Arc<ClientConfig>) -> io::Result<()> {
        if self.at < self.came.len() {
            return Err(Error::new(ErrorKind::InvalidData, "words before the lock"));
        }
        let name = ServerName::try_from(host.to_string()).map_err(|_| Error::new(ErrorKind::InvalidInput, "no name of a host"))?;
        let mut tls = ClientConnection::new(config.clone(), name).map_err(Error::other)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut self.socket)?;
        }
        self.tls = Some(tls);
        Ok(())
    }

    pub fn is_private(&self) -> bool {
        self.tls.is_some()
    }

    /// For how long to wait for the next words. `None` for as long as usual.
    pub fn patience(&self, time: Option<Duration>) {
        let _ = self.socket.set_read_timeout(Some(time.unwrap_or(PATIENCE)));
    }

    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.tls {
            Some(tls) => {
                let mut stream = Stream::new(tls, &mut self.socket);
                stream.write_all(bytes)?;
                stream.flush()
            }
            None => self.socket.write_all(bytes),
        }
    }

    fn more(&mut self) -> io::Result<()> {
        if self.at > 0 {
            self.came.drain(..self.at);
            self.at = 0;
        }
        if self.came.len() > LONGEST {
            return Err(Error::new(ErrorKind::InvalidData, "too much at once"));
        }
        let had = self.came.len();
        self.came.resize(had + (32 << 10), 0);
        let read = loop {
            let read = match &mut self.tls {
                Some(tls) => Stream::new(tls, &mut self.socket).read(&mut self.came[had..]),
                None => self.socket.read(&mut self.came[had..]),
            };
            match read {
                Err(trouble) if trouble.kind() == ErrorKind::Interrupted => {}
                read => break read,
            }
        };
        self.came.truncate(had + *read.as_ref().unwrap_or(&0));
        if read? == 0 { Err(ErrorKind::UnexpectedEof.into()) } else { Ok(()) }
    }

    /// The next line, without its end.
    pub fn line(&mut self) -> io::Result<Vec<u8>> {
        let mut looked = 0;
        loop {
            if let Some(n) = memchr::memchr(b'\n', &self.came[self.at + looked..]) {
                let end = self.at + looked + n;
                let line = &self.came[self.at..end];
                let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
                self.at = end + 1;
                return Ok(line);
            }
            looked = self.came.len() - self.at;
            self.more()?;
        }
    }

    /// Exactly so many bytes.
    pub fn take(&mut self, count: usize) -> io::Result<Vec<u8>> {
        if count > LONGEST * 4 {
            return Err(Error::new(ErrorKind::InvalidData, "too much at once"));
        }
        let mut all = Vec::with_capacity(count);
        loop {
            let some = (count - all.len()).min(self.came.len() - self.at);
            all.extend(&self.came[self.at..self.at + some]);
            self.at += some;
            if all.len() == count {
                return Ok(all);
            }
            self.more()?;
        }
    }

    /// Sleeps until the service or somebody in this program has something to say.
    pub fn wait(&mut self, pipe: RawFd, time: Duration) -> io::Result<Woke> {
        if self.at < self.came.len() {
            return Ok(Woke::Said);
        }
        if let Some(tls) = &mut self.tls
            && tls.process_new_packets().map_err(Error::other)?.plaintext_bytes_to_read() > 0
        {
            return Ok(Woke::Said);
        }
        let mut both = [self.socket.as_raw_fd(), pipe].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: the two entries are ours, and both handles stay open meanwhile.
        let count = unsafe { libc::poll(both.as_mut_ptr(), 2, time.as_millis().min(i32::MAX as u128) as i32) };
        Ok(match count {
            0 => Woke::Late,
            1.. if both[1].revents != 0 => Woke::Called,
            1.. => Woke::Said,
            _ if Error::last_os_error().kind() == ErrorKind::Interrupted => Woke::Late,
            _ => return Err(Error::last_os_error()),
        })
    }
}

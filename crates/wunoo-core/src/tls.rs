//! Mutual TLS 1.3 without certificate authorities.
//!
//! Peers are identified by key. The verifiers below check that the peer really
//! holds the key in its certificate (the handshake signature) and, when dialling
//! a known device, that it is the expected key. Whether an identified peer is
//! *paired* is decided by `node.rs` before any feature message is accepted.

use std::{sync::Arc, time::Duration};

use anyhow::{Result, anyhow};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::{
    CertificateError, DigitallySignedStruct, DistinguishedName, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};

use crate::{
    flow::Flows,
    identity::{DeviceId, Identity, id_of_cert},
    proto::ALPN,
};

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

#[derive(Debug)]
struct KeyVerifier {
    provider: Arc<CryptoProvider>,
    expected: Option<DeviceId>,
}

impl KeyVerifier {
    fn check(&self, cert: &CertificateDer<'_>) -> Result<(), Error> {
        let id = id_of_cert(cert)
            .map_err(|_| Error::InvalidCertificate(CertificateError::BadEncoding))?;
        match &self.expected {
            Some(e) if *e != id => {
                Err(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
            }
            _ => Ok(()),
        }
    }

    fn verify_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }
}

impl ServerCertVerifier for KeyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(end_entity).map(|_| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 is not used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verify_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ClientCertVerifier for KeyVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(end_entity).map(|_| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 is not used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verify_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

/// Whoever keeps a link warm says something after such a silence. One side is enough, and it is
/// not the one on battery.
const WARM: Duration = Duration::from_secs(8);
/// The other one only asks if it hears nothing of that, as a phone may be asleep.
const ASKS: Duration = Duration::from_secs(12);

/// Through the internet, over a mobile network, every word wakes the radio of a phone for seconds. But whatever is
/// in between forgets a link on which nothing is said, often after half a minute.
const WARM_FAR: Duration = Duration::from_secs(25);

/// How a link is that comes through the internet.
fn far(warm: bool) -> Arc<quinn::TransportConfig> {
    let mut t = common();
    t.max_idle_timeout(Some(Duration::from_secs(80).try_into().unwrap()));
    t.keep_alive_interval(Some(if warm { WARM_FAR } else { WARM_FAR + Duration::from_secs(5) }));
    Arc::new(t)
}

fn transport(warm: bool) -> Arc<quinn::TransportConfig> {
    let mut t = common();
    t.max_idle_timeout(Some(Duration::from_secs(25).try_into().unwrap()));
    t.keep_alive_interval(Some(if warm { WARM } else { ASKS }));
    Arc::new(t)
}

fn common() -> quinn::TransportConfig {
    let mut t = quinn::TransportConfig::default();
    // One file fills a fast Wi-Fi link at realistic latencies. What is on its way counts as
    // sent, so more would only let the progress run ahead.
    t.stream_receive_window((4u32 * 1024 * 1024).into());
    t.receive_window((16u32 * 1024 * 1024).into());
    // Far more than the files on their way, see `UNCONFIRMED`: a message that finds this
    // full has to wait, whatever its priority.
    t.send_window(32 * 1024 * 1024);
    t.congestion_controller_factory(Arc::new(Flows));
    // A guess, for as long as nothing came back: a first packet that gets lost is sent again after
    // three times this.
    t.initial_rtt(Duration::from_millis(100));
    // A file manager looks at many files at once, see `far.rs`.
    t.max_concurrent_bidi_streams(32u32.into());
    t.max_concurrent_uni_streams(64u32.into());
    t
}

/// The same for a link that comes through the internet.
pub fn far_server_config(me: &Identity, warm: bool) -> Result<quinn::ServerConfig> {
    let mut c = server_config(me, warm)?;
    c.transport_config(far(warm));
    Ok(c)
}

/// And to go out to one, with what opens it.
pub fn far_client_config(me: &Identity, expected: DeviceId, warm: bool, secret: crate::door::Secret) -> Result<quinn::ClientConfig> {
    let mut c = client_config(me, Some(expected), warm)?;
    c.transport_config(far(warm));
    c.initial_dst_cid_provider(Arc::new(move || secret.knock()));
    Ok(c)
}

/// `warm`: this side keeps the links warm.
pub fn server_config(me: &Identity, warm: bool) -> Result<quinn::ServerConfig> {
    let provider = provider();
    let mut tls = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(Arc::new(KeyVerifier { provider, expected: None }))
        .with_single_cert(vec![me.cert.clone()], me.private_key())?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut c = quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    c.transport_config(transport(warm));
    Ok(c)
}

pub fn client_config(
    me: &Identity,
    expected: Option<DeviceId>,
    warm: bool,
) -> Result<quinn::ClientConfig> {
    let provider = provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(KeyVerifier { provider, expected }))
        .with_client_auth_cert(vec![me.cert.clone()], me.private_key())?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut c = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    c.transport_config(transport(warm));
    Ok(c)
}

/// The authenticated id of whoever is on the other end.
pub fn peer_id(conn: &quinn::Connection) -> Result<DeviceId> {
    let certs = conn
        .peer_identity()
        .and_then(|i| i.downcast::<Vec<CertificateDer<'static>>>().ok())
        .ok_or_else(|| anyhow!("peer sent no certificate"))?;
    id_of_cert(certs.first().ok_or_else(|| anyhow!("peer sent no certificate"))?)
}

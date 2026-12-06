//! Parse bounded public certificates for one user-managed connection.
use std::sync::Arc;
use ureq::rustls::pki_types::{pem::PemObject, CertificateDer};
use ureq::rustls::{ClientConfig, RootCertStore};

pub(super) fn config(pem: &str) -> Result<Option<Arc<ClientConfig>>, String> {
    if pem.is_empty() {
        return Ok(None);
    }
    let invalid = || "invalid custom provider CA certificate".to_owned();
    if pem.len() > 16_384
        || pem
            .bytes()
            .any(|byte| !(byte.is_ascii_alphanumeric() || b"+/=- \t\r\n".contains(&byte)))
    {
        return Err(invalid());
    }
    let mut roots = RootCertStore::empty();
    let mut remaining = pem.trim();
    while !remaining.is_empty() {
        if !remaining.starts_with("-----BEGIN CERTIFICATE-----") {
            return Err(invalid());
        }
        let end = remaining
            .find("-----END CERTIFICATE-----")
            .ok_or_else(invalid)?
            + "-----END CERTIFICATE-----".len();
        let (section, rest) = remaining.split_at(end);
        let certificate =
            CertificateDer::from_pem_slice(section.as_bytes()).map_err(|_| invalid())?;
        roots.add(certificate).map_err(|_| invalid())?;
        remaining = rest.trim();
    }
    if roots.is_empty() {
        return Err(invalid());
    }
    client_config(roots).map(|config| Some(Arc::new(config)))
}

fn client_config(roots: RootCertStore) -> Result<ClientConfig, String> {
    // ureq's normal public connections keep their own provider. Use the
    // hybrid-capable provider only for connections with explicit private trust.
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    Ok(ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| "invalid custom provider TLS configuration".to_owned())?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{NamedGroup, SignatureScheme};

    #[test]
    fn custom_tls_prefers_hybrid_and_verifies_ml_dsa() {
        let config = client_config(RootCertStore::empty()).unwrap();
        let provider = config.crypto_provider();
        assert_eq!(provider.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
        assert!(provider
            .kx_groups
            .iter()
            .any(|group| group.name() == NamedGroup::X25519));
        let schemes = provider
            .signature_verification_algorithms
            .supported_schemes();
        assert!(schemes.contains(&SignatureScheme::ML_DSA_65));
        assert!(schemes.contains(&SignatureScheme::ML_DSA_87));
    }
}

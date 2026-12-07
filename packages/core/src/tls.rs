//! The TLS of every HTTPS request the launcher makes: rustls on aws-lc-rs, which offers the hybrid post-quantum
//! key exchange X25519MLKEM768 first and X25519 alone to a server that does not speak it.

/// Makes aws-lc-rs the process's rustls provider. Every binary calls it first thing: ureq takes the process
/// provider for each request, and this build of it has no other one to fall back on.
pub fn install() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use rustls::NamedGroup;

    #[test]
    fn the_hybrid_post_quantum_key_exchange_is_offered_first() {
        super::install();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        let groups: Vec<NamedGroup> = provider.kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(groups.first(), Some(&NamedGroup::X25519MLKEM768));
        assert!(groups.contains(&NamedGroup::X25519));
    }
}

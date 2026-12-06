use super::*;

#[test]
fn gateway_default_accepts_a_slow_reply_and_explicit_limit_still_fails_open() {
    for (delay, timeout) in [(3_250, None), (400, Some(0.1))] {
        let (_root, data, event) = fixture("openai", false, BOTH_KEYS, 120);
        let (endpoint, stop, server) =
            custom_server_with_delay("openai", "", Duration::from_millis(delay));
        configure(&data, &endpoint, "openai", "none");
        if let Some(timeout) = timeout {
            let filename = data.join("config.json");
            let mut config: Value = serde_json::from_slice(&fs::read(&filename).unwrap()).unwrap();
            config["timeout_seconds"] = json!(timeout);
            fs::write(filename, config.to_string()).unwrap();
            assert_eq!(invoke(&data, &endpoint, &event), json!({}));
            assert_eq!(health(&data)["last_error"], "Decision request timed out");
            assert!(!data.join("outputs").exists());
        } else {
            assert_replacement(&data, &endpoint, &event);
        }
        stop.store(true, Ordering::Relaxed);
        let requests = server.join().unwrap();
        if timeout.is_some() {
            assert_eq!(requests.len(), 1);
        } else {
            assert!(!requests.is_empty());
        }
    }
}

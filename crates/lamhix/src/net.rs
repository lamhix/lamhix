//! Requests to the internet: updates, exchange rates and the AI.

use std::sync::OnceLock;
use std::time::Duration;

use ureq::Agent;
use ureq::config::ConfigBuilder;
use ureq::typestate::AgentScope;

/// For every request. A server that stops answering ends it, or what waits for it would
/// wait until Lamhix is started again.
pub fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| with(Duration::from_secs(30)))
}

/// For an AI, which may think for minutes before the first word. What it says when it turns
/// a request down is read too.
pub fn thinker() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = timeouts(Duration::from_secs(30))
            .timeout_per_read(Some(Duration::from_secs(300)))
            .http_status_as_error(false);
        config.build().into()
    })
}

/// A download may take long, but not be silent for longer than `patience`.
fn with(patience: Duration) -> Agent {
    timeouts(patience).build().into()
}

fn timeouts(patience: Duration) -> ConfigBuilder<AgentScope> {
    Agent::config_builder()
        .timeout_resolve(Some(patience))
        .timeout_connect(Some(patience))
        .timeout_per_read(Some(patience))
        .timeout_per_write(Some(patience))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_server_is_given_up() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let began = std::time::Instant::now();
        // It takes the connection and says nothing.
        assert!(with(Duration::from_millis(200)).get(&url).call().is_err());
        assert!(began.elapsed() < Duration::from_secs(5));
    }
}

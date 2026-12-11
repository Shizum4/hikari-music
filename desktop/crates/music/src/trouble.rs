const LOST: &[&str] = &[
    "error sending request",
    "error trying to connect",
    "connection refused",
    "connection reset",
    "connection closed",
    "connection aborted",
    "connection timed out",
    "connect timeout",
    "network is unreachable",
    "network is down",
    "host is unreachable",
    "no route to host",
    "dns error",
    "failed to lookup address",
    "name resolution",
    "nodename nor servname",
    "no such host",
    "operation timed out",
    "request timed out",
    "timed out",
    "os error 101",
    "os error 110",
    "os error 113",
    "could not be reached",
    "could not reach",
    "unreachable",
    "offline",
];

pub fn offline(reason: &str) -> bool {
    let reason = reason.to_lowercase();
    LOST.iter().any(|fragment| reason.contains(fragment))
}

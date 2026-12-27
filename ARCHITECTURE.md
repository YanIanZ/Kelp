# Target design
HTTPS discovery → authenticated legacy UDP session → bounded input queue → ComfortEngine tick → world and player state → durable transaction → outbound events.

The session owner supplies player identity. Ignore client identity fields for authority. Reject malformed input before mutation. Coalesce movement per tick and disconnect on sustained overload. Keep transfers ordered with durable idempotency keys. On shutdown stop admission, drain saves and report failures before exit. These are design contracts pending integration.

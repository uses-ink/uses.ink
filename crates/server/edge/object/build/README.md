# uses-ink-edge-object-build

The state machine of the Durable Object that owns the builds of one handle (decision 0281), with no Worker in
it. A `Machine` holds at most one running build, gives it a lease that every event renews, plans the retries of
a failed attempt with a backoff, keeps the live log as the typed `build::Event` stream in a bounded `Ring` read
by cursor, cancels, and reaps a build whose lease or wall time ran out. It reads no clock: every call says what
time it is. The object is a shell around it (`uses-ink-edge-worker`, `uses-ink-edge-app`).

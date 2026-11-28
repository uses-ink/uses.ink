# uses-ink-build-container

The build port over a container (decision 0282): `Container` starts a container with no internet, posts one
job to the builder in it, relays its events as `Event::Relayed`, and reads the manifest and every blob it
names back from the store before it says a deploy was made. The transport is the `Containers` port
(Cloudflare Containers hosted, `Fake` in `uses-ink-build-process` for the suite). `Gateway` is what the
Worker's egress handler does with the builder's blob requests; `wire` is the job and the answer.

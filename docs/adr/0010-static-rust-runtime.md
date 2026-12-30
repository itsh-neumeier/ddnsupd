# ADR 0010: Static Rust runtime for release 0.2.0

- Status: Accepted for implementation and release verification
- Date: 2026-12-30
- Amends: ADR 0007 application runtime; service boundaries stay unchanged

Release verification found fixed distribution advisories in the previously
pinned cc-debian13 image. Updating to the current cc digest removed those but
left CVE-2026-146838 in its glibc package. Debian's tracker still lists the
stable/security package as affected. No vulnerability exclusion is introduced.

The API uses Rustls for TLS and has no subprocess or native OpenSSL runtime
requirement. Build the published Linux/amd64 binary for
`x86_64-unknown-linux-musl`, with musl-tools in the Debian builder and an explicit
C compiler for ring's existing native code. Verify that the resulting ELF has
no INTERP program header. Run in the digest-pinned official static-debian13
distroless image, retaining CA certificates, UID/GID 10001, read-only filesystem,
the existing healthcheck and all Compose/data/network interfaces.

The Go engine remains CGO-disabled in scratch. Default Rust host-target
format/Clippy/tests still run in CI. The actual static release binary must also
pass the existing PostgreSQL/API, recovery and browser tests through the built
QA image, plus startup and read-only public DNS/TLS discovery verification.
Release image scans continue to gate all HIGH/CRITICAL findings. PostgreSQL
remains its independent official image, outside the two published app images.

Sources: [Debian CVE status](https://security-tracker.debian.org/tracker/CVE-2026-146838),
[official Distroless images](https://github.com/GoogleContainerTools/distroless).

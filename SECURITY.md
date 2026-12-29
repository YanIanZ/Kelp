# Security policy

## Supported versions

No version is released. Only the latest commit on `main` receives fixes. Do not run Kelp
as a public service, see [deployment](DEPLOYMENT.md).

## Reporting a vulnerability

Report privately through
[GitHub security advisories](https://github.com/YanIanZ/Kelp/security/advisories/new).
Do not open a public issue or pull request.

Please include:

- the commit and operating system
- the steps to reproduce, with synthetic accounts
- the effect you expect

Leave out real credentials, recorded traffic and personal data. Test only servers that
belong to you. There is no bounty and no guaranteed response time.

## More

- [Security notes](docs/engineering/SECURITY_NOTES.md): trust boundaries and known limits
- [Transport](docs/engineering/TRANSPORT_SECURITY.md): why other machines need WireGuard
- [Self-review](docs/reports/SECURITY_REVIEW.md). An independent review is still missing

# Security

## Reporting a vulnerability

Please [report it privately on GitHub](https://github.com/juliankoehn/trinday/security/advisories/new), not in an issue. Say what you found, how to repeat it and what someone could do with it. English or German is fine.

You get an answer within three working days. We tell you what we make of it and when we expect a fix, and name you in the advisory if you like. There is no bounty.

| Severity | We aim to release a fix within |
| --- | --- |
| Critical | 7 days |
| High | 30 days |
| Others | 90 days |

The same goes for vulnerabilities in what we build on. When one cannot be used against Trinday, we write down why and may take longer.

## What to test

Only an installation of your own, see [deploy/README.md](deploy/README.md) and `scripts/dev`. Please leave alone the service at trinday.com and the data of other people: no scans, no load tests, no attempts to get into accounts that are not yours.

## Supported versions

Only the [latest release](https://github.com/juliankoehn/trinday/releases/latest). The server and the desktop app tell you about it or install it by themselves.

## Checking a release

The files are signed, and the app and the server check that before they install anything. From the first release after 0.1.15 on, GitHub also proves that they were built here, from this code:

```bash
gh attestation verify <file> --repo juliankoehn/trinday
```

`trinday-sbom-<version>.tar.gz` lists all packages in the app and the server image, in the CycloneDX format.

How we protect data is described in [docs/controls.md](docs/controls.md).

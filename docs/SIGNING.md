# Code signing

Windows refuses to execute an unsigned build when the machine's policy says so, and
the message it gives is just "access denied". That is already measured on the
development machine (`docs/STATUS.md`), so signing is not cosmetic: it is the
difference between a package that starts and one that does not.

The code side is ready. The certificate is the part that needs a person.

## Options, as of 2026

| route | cost | publisher the user sees | who qualifies |
|---|---|---|---|
| **SignPath Foundation** | free | "SignPath Foundation" | open-source projects with an OSI licence, no commercial dual-licensing |
| **Certum Open Source** | from ~€49–70, plus a smartcard (~€29/yr) | "Open Source Developer" and the author's name | individuals with a public project |
| **Azure Artifact Signing** (ex Trusted Signing) | US$9.99/month | the publisher | individuals **only in the US and Canada**; organisations 1–20 business days |
| self-signed | free | "Unknown publisher" | useless for distribution; only for internal testing |

For a project like this one — open source, no revenue, author outside the US/Canada —
the realistic pair is **SignPath Foundation** (free) or **Certum OSS** (cheap, shows
your name).

Sources: my-ssl.com/learn/open-source-code-signing-certificate,
comparecheapssl.com/free-code-signing-certificate-and-how-to-get-it,
licenseseat.com/azure-trusted-signing.

## What the pipeline expects

`scripts/package.ps1 -Sign` signs and verifies the three executables with
`signtool`. It accepts either a PFX file or a certificate already installed in the
store:

```powershell
# PFX (what a Certum order gives you after importing it)
$env:UMML_SIGN_PFX      = "C:\certs\umml.pfx"
$env:UMML_SIGN_PASSWORD = "…"
pwsh -File scripts/package.ps1 -Sign

# Certificate in the store, by thumbprint (smartcard)
$env:UMML_SIGN_THUMBPRINT = "ABCD…"
pwsh -File scripts/package.ps1 -Sign
```

Each binary is signed with SHA-256 and a DigiCert timestamp, then checked with
`signtool verify /pa`. The build fails if any step fails: an unsigned binary in a
"trusted" package is worse than an honest unsigned package.

Without `-Sign`, the package is still built, the README says it is unsigned, and the
user is told what Windows may do about it.

## SignPath in CI

SignPath holds the key; the build submits artifacts to it. When the application is
approved, uncomment the step in `.github/workflows/rust-release.yml` and set the
repository secrets it names (`SIGNPATH_API_TOKEN`, organisation id, project slug,
signing policy slug). The release workflow already uploads `dist/*.zip` and
`dist/SHA256SUMS.txt`.

## Applying

**SignPath Foundation**

1. the project must be public, under an OSI licence, and buildable by CI;
2. apply through signpath.org with the repository URL and the licence;
3. after approval, add the GitHub secrets and uncomment the CI step.

**Certum Open Source**

1. order the "Open Source Code Signing" certificate; the order is verified against
   the public repository;
2. the certificate arrives on a card or as a downloadable profile, depending on the
   product; import it into the Windows certificate store;
3. sign by thumbprint, or export a PFX and use the PFX route.

## What signing does not do

- **It does not create trust instantly.** SmartScreen reputation is earned by
  download volume over time; a brand-new certificate can still warn.
- **It does not replace the checksums.** `SHA256SUMS.txt` is inside the package and
  next to the zip; users should verify before running.
- **It does not fix the machine policy that blocks copies.** That policy is about
  the binary being unknown; a signed binary is a different case, but a corporate
  policy can still refuse it.

## Verifying a release by hand

```powershell
Get-AuthenticodeSignature .\umml_ui.exe | Format-List Status, SignerCertificate
signtool verify /pa .\umml.exe
Get-FileHash .\umml.exe -Algorithm SHA256
```

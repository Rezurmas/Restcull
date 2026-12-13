# Code signing Restcull.exe

An unsigned exe makes Windows SmartScreen show "Windows protected your PC". Signing removes the warning once the
certificate has built reputation. Options, cheapest first:

## 1. SignPath Foundation (free for open source) — recommended

Conditions (https://signpath.org/terms.html, checked 2026-12-11) and where Restcull stands:

| Condition | Restcull |
|---|---|
| OSI-approved license, no commercial dual licensing | MIT (see LICENSE) |
| No proprietary component in the signed package | uv (MIT/Apache), MediaPipe models (Apache-2.0), ONNX Runtime (MIT); see THIRD-PARTY.txt |
| Actively maintained, already released in the form to sign | tags `v*` publish `Restcull.exe` (release.yml) |
| Functionality described on the download page | README |
| Binary built from source in a verifiable way | GitHub Actions (release.yml), no local builds are signed |
| MFA on SignPath and on GitHub for every team member | to do by the owner |
| Product name and version metadata fixed in the signed files | `build.rs` sets ProductName; set the same version in every build (Cargo.toml) |
| Every release is approved manually | yes, by design |

Steps (owner):

1. Apply at https://signpath.org/apply with the repository URL.
2. After approval create the SignPath project `restcull`, an artifact configuration for `Restcull.exe`
   (PE file, metadata restriction: product name `Restcull`) and the signing policy `release-signing` (manual approval).
3. Add the repository secret `SIGNPATH_API_TOKEN` and the variables `SIGNPATH_ORGANIZATION_ID`.
4. In `.github/workflows/release.yml` upload the unsigned exe as an artifact, then add the step below after it, and
   attach the signed file to the release instead of the unsigned one:

```yaml
      - uses: signpath/github-action-submit-signing-request@v1
        with:
          api-token: ${{ secrets.SIGNPATH_API_TOKEN }}
          organization-id: ${{ vars.SIGNPATH_ORGANIZATION_ID }}
          project-slug: restcull
          signing-policy-slug: release-signing
          github-artifact-id: ${{ steps.upload.outputs.artifact-id }}
          wait-for-completion: true
          output-artifact-directory: signed
```

(Check the action's current inputs in its README before the first run: they change between major versions.)

## 2. Azure Trusted Signing (paid, ~10 USD/month)

Works for individuals and organisations in supported countries; identity validation takes days. Signing from CI
with `azure/trusted-signing-action`.

## 3. A commercial OV/EV certificate

OV certificates no longer give instant SmartScreen reputation; EV does, but costs the most and needs a hardware token
or cloud HSM. Not worth it for a free tool.

Until one of these is set up, `Restcull.exe.sha256` next to every release lets users verify the download.

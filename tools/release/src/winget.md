Lamhix VERSION, by its author: https://github.com/lamhix/lamhix/releases/tag/vVERSION

`winget validate`, `winget install --manifest`, `winget list` and `winget uninstall` ran with these files on a Windows Server runner of GitHub Actions. The installer has no code signing certificate, so that ran with `SEE_MASK_NOZONECHECKS=1`.

- [x] Signed the [Contributor License Agreement](https://cla.opensource.microsoft.com)
- [x] Checked that there aren't other open [pull requests](https://github.com/microsoft/winget-pkgs/pulls) for the same manifest update/change
- [x] This PR only modifies one (1) manifest
- [x] Validated manifest with `winget validate --manifest <path>`
- [x] Tested manifest with `winget install --manifest <path>`
- [x] Manifest conforms to the [1.28 schema](https://github.com/microsoft/winget-pkgs/tree/master/doc/manifest/schema/1.28.0)

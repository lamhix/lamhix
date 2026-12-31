# Lamhix from the disk image of a release, for Homebrew on macOS. It goes into a tap of our
# own (lamhix/homebrew-tap, as Casks/lamhix.rb): Homebrew's takes only apps that Apple
# notarized.
#
# tools/release sets the version and the sum.
cask "lamhix" do
  version "0.3.1"
  sha256 "a4e6876be1f9e67a3f4db74f48a3b0ac975106de756800496ad862f5b25d050c"

  url "https://github.com/lamhix/lamhix/releases/download/v#{version}/lamhix-#{version}-macos-universal.dmg"
  name "Lamhix"
  desc "Keyboard launcher for apps, files, windows, clipboard history and extensions"
  homepage "https://lamhix.com/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on :macos

  app "Lamhix.app"

  uninstall quit: "com.lamhix.launcher"

  # Start at login is here and not above: that runs at each upgrade too, and would turn it off.
  zap launchctl: "com.lamhix.launcher",
      trash:     [
        "~/Library/Application Support/lamhix",
        "~/Library/Caches/lamhix",
      ]

  caveats <<~EOS
    macOS doesn't open Lamhix the first time, as Apple hasn't checked it. Open it once, then
    press Open Anyway at the bottom of System Settings > Privacy & Security.
  EOS
end

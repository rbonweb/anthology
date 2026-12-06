# typed: false
# frozen_string_literal: true

# Homebrew formula for atl - Anthology Token Layer
# To install: brew tap atl-ai/tap && brew install atl
class Atl < Formula
  desc "High-performance CLI proxy to minimize LLM token consumption"
  homepage "https://www.rtk-ai.app"
  version "0.1.0"
  license all_of: ["Apache-2.0", "BUSL-1.1"]

  on_macos do
    on_intel do
      url "https://github.com/rtk-ai/rtk/releases/download/v#{version}/atl-x86_64-apple-darwin.tar.gz"
      sha256 "PLACEHOLDER_SHA256_INTEL"
    end

    on_arm do
      url "https://github.com/rtk-ai/rtk/releases/download/v#{version}/atl-aarch64-apple-darwin.tar.gz"
      sha256 "PLACEHOLDER_SHA256_ARM"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/rtk-ai/rtk/releases/download/v#{version}/atl-x86_64-unknown-linux-musl.tar.gz"
      sha256 "PLACEHOLDER_SHA256_LINUX_INTEL"
    end

    on_arm do
      url "https://github.com/rtk-ai/rtk/releases/download/v#{version}/atl-aarch64-unknown-linux-musl.tar.gz"
      sha256 "PLACEHOLDER_SHA256_LINUX_ARM"
    end
  end

  def install
    bin.install "atl"
  end

  test do
    assert_match "atl #{version}", shell_output("#{bin}/atl --version")
  end
end

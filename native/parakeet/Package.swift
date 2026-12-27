// swift-tools-version: 6.0
import Foundation
import PackageDescription

// Test build: uses a FluidAudio checkout (v0.17.7, Apache 2.0) on this Mac.
let fluidAudio = ProcessInfo.processInfo.environment["FLUIDAUDIO_DIR"]
    ?? NSHomeDirectory() + "/codes/FluidAudio"

let package = Package(
    name: "notabo-parakeet",
    platforms: [.macOS(.v14)],
    dependencies: [.package(name: "FluidAudio", path: fluidAudio)],
    targets: [
        .executableTarget(name: "notabo-parakeet", dependencies: ["FluidAudio"])
    ]
)

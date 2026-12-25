// A player that makes no sound. macOS shows it under Now Playing, and it writes
// what it is told to do.
import AppKit
import MediaPlayer

setvbuf(stdout, nil, _IOLBF, 0)
let commands = MPRemoteCommandCenter.shared(), now = MPNowPlayingInfoCenter.default()
func play(_ playing: Bool) -> MPRemoteCommandHandlerStatus {
    now.nowPlayingInfo = [MPMediaItemPropertyTitle: "Test music", MPMediaItemPropertyPlaybackDuration: 600, MPNowPlayingInfoPropertyElapsedPlaybackTime: 1, MPNowPlayingInfoPropertyPlaybackRate: playing ? 1.0 : 0.0]
    now.playbackState = playing ? .playing : .paused
    print(playing ? "plays" : "paused")
    return .success
}
commands.playCommand.addTarget { _ in play(true) }
commands.pauseCommand.addTarget { _ in play(false) }
commands.togglePlayPauseCommand.addTarget { _ in play(now.playbackState != .playing) }
_ = play(true)
NSApplication.shared.setActivationPolicy(.accessory)
NSApplication.shared.run()

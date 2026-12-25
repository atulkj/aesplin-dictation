// What is playing, asked through osascript, which macOS lets see it.
function run(argv) {
  $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/').load;
  const request = $.NSClassFromString('MRNowPlayingRequest');
  const playing = request.localIsPlaying;
  const path = request.localNowPlayingPlayerPath;
  const app = path.isNil() || path.client.isNil() ? '' : ObjC.unwrap(path.client.bundleIdentifier);
  let sent = 'nothing';
  ObjC.bindFunction('MRMediaRemoteSendCommand', ['bool', ['int', 'id']]);
  if (argv[0] == 'pause' && playing) sent = 'pause ' + $.MRMediaRemoteSendCommand(1, $());
  if (argv[0] == 'play' && !playing) sent = 'play ' + $.MRMediaRemoteSendCommand(0, $());
  if (sent != 'nothing') delay(argv[1] || 0.05);
  return 'app "' + app + '" playing ' + playing + ', sent ' + sent + ', now playing ' + request.localIsPlaying;
}

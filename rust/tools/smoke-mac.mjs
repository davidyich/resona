// Smoke-test the signed bundle from package-mac.mjs in a fresh macOS session.
// Never use "open -a": LaunchServices may route the request to another copy.
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readlinkSync,
  rmSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const [channel, path, ...other] = process.argv.slice(2)
if (!['Test', 'Stable'].includes(channel) || !path || other.length)
  throw Error('Usage: node rust/tools/smoke-mac.mjs Test|Stable /path/to/Resona.app')
if (process.platform !== 'darwin' || process.arch !== 'arm64') throw Error('Run on Apple Silicon')
const bundle = resolve(path)
const verify = fileURLToPath(new URL('./package-mac.mjs', import.meta.url))
const { version, appId, productName } = JSON.parse(
  execFileSync(process.execPath, [verify, channel, '--verify', bundle], {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
  }),
)
const contents = join(bundle, 'Contents')
const programs = join(contents, 'MacOS')
const resources = join(contents, 'Resources')

// Select the signed child's window by PID and read glyphs from its screenshot.
// Vision inspects the image without using the accessibility tree.
const source = `
#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <Vision/Vision.h>
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int read_text(const char *path, bool fast) {
    NSURL *url = [NSURL fileURLWithPath:@(path)];
    VNImageRequestHandler *image = [[VNImageRequestHandler alloc] initWithURL:url options:@{}];
    VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc] init];
    request.recognitionLevel = fast ? VNRequestTextRecognitionLevelFast : VNRequestTextRecognitionLevelAccurate;
    request.usesLanguageCorrection = !fast;
    request.recognitionLanguages = @[@"en-US"];
    NSError *error = nil;
    if (![image performRequests:@[request] error:&error]) {
        fprintf(stderr, "Window OCR failed: %s\\n", error.localizedDescription.UTF8String);
        return 9;
    }
    for (VNRecognizedTextObservation *line in request.results) {
        VNRecognizedText *text = [line topCandidates:1].firstObject;
        if (text) puts(text.string.UTF8String);
    }
    return 0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc == 3 && !strcmp(argv[1], "read-text")) return read_text(argv[2], false);
        if (argc == 3 && !strcmp(argv[1], "read-fast")) return read_text(argv[2], true);
        if (argc != 4) return 1;
        if (!strcmp(argv[1], "load")) {
            void *window = dlopen(argv[2], RTLD_NOW | RTLD_LOCAL);
            if (!window || !dlsym(window, "resona_material")) return 2;
            void *speech = dlopen(argv[3], RTLD_NOW | RTLD_LOCAL);
            if (!speech || !dlsym(speech, "transcribe_abi_struct_size")) return 3;
            if (!MTLCreateSystemDefaultDevice()) return 4;
            return 0;
        }
        pid_t pid = atoi(argv[2]);
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!app || ![app.bundleIdentifier isEqualToString:@(argv[3])]) return 5;
        if (!strcmp(argv[1], "quit")) return [app terminate] ? 0 : 6;
        if (![app isFinishedLaunching]) return 7;
        NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        for (NSDictionary *window in windows) {
            if ([window[(__bridge NSString *)kCGWindowOwnerPID] intValue] != pid) continue;
            if ([window[(__bridge NSString *)kCGWindowLayer] intValue] != 0) continue;
            NSDictionary *bounds = window[(__bridge NSString *)kCGWindowBounds];
            if ([bounds[@"Width"] doubleValue] < 560 || [bounds[@"Height"] doubleValue] < 410) continue;
            CGWindowID windowID = [window[(__bridge NSString *)kCGWindowNumber] unsignedIntValue];
            if (windowID == kCGNullWindowID) continue;
            printf("%u\\n", windowID);
            return 0;
        }
        return 8;
    }
}
`

function checkWindowText(probe, windowId, screenshot) {
  execFileSync('/usr/sbin/screencapture', ['-x', '-o', '-l', windowId, screenshot], {
    timeout: 10_000,
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  if (!existsSync(screenshot)) throw Error('Could not capture the GPUI window for OCR')
  // Loading the language correction model can outlast the first check on a
  // fresh Mac. Require the same three labels from either Vision recognizer.
  const read = (mode) => execFileSync(probe, [mode, screenshot], { encoding: 'utf8', timeout: 10_000 })
  const matches = (text) => {
    const words = text
      .toLowerCase()
      .replace(/[^a-z]+/g, ' ')
      .trim()
    return ['how will you use resona', 'dictation only', 'dictation and meetings'].every((label) =>
      words.includes(label),
    )
  }
  let text = ''
  try {
    text = read('read-fast')
  } catch (error) {
    if (error.code !== 'ETIMEDOUT') throw error
  }
  if (!matches(text)) text = read('read-text')
  if (!matches(text))
    throw Error(
      'Expected visible welcome text in GPUI window ' + windowId + ', OCR read ' + JSON.stringify(text),
    )
}

async function checkLaunch(temp) {
  const probe = join(temp, 'probe')
  execFileSync(
    '/usr/bin/xcrun',
    [
      '--sdk',
      'macosx',
      'clang',
      '-target',
      'arm64-apple-macos13.0',
      '-fobjc-arc',
      '-framework',
      'AppKit',
      '-framework',
      'CoreGraphics',
      '-framework',
      'Metal',
      '-framework',
      'Vision',
      '-x',
      'objective-c',
      '-',
      '-o',
      probe,
    ],
    { input: source, stdio: ['pipe', 'ignore', 'inherit'] },
  )
  const profile = join(temp, 'profile')
  const home = join(temp, 'home')
  const tmp = join(temp, 'tmp')
  for (const dir of [profile, home, tmp]) mkdirSync(dir, { mode: 0o700 })
  const env = {
    HOME: home,
    CFFIXED_USER_HOME: home,
    TMPDIR: tmp + '/',
    RESONA_PROFILE: profile,
    PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
    LANG: 'en_US.UTF-8',
  }
  const options = { env, cwd: temp, stdio: 'ignore' }
  const run = (binary, ...args) => spawnSync(binary, args, { ...options, timeout: 10_000 }).status
  const loaded = run(
    probe,
    'load',
    join(resources, 'bin/libresona_window.dylib'),
    join(resources, 'speech/libtranscribe.dylib'),
  )
  if (loaded === 4) throw Error('No Metal device available on this runner')
  if (loaded !== 0) throw Error('Loading the bundled native libraries failed (probe ' + loaded + ')')
  if (
    run(join(programs, 'resona-cli')) !== 2 ||
    run(join(programs, 'resona-read'), '--help') !== 0 ||
    run(join(resources, 'bin/ffmpeg'), '-version') !== 0
  )
    throw Error('CLI or FFmpeg launch failed')

  const child = spawn(
    join(programs, productName),
    ['--user-data-dir=' + profile, '--onboarding', '--lang=en', '--size=800x600'],
    options,
  )
  await once(child, 'spawn')
  const exited = once(child, 'exit')
  const running = () => child.exitCode === null && child.signalCode === null
  const inspect = (action) =>
    spawnSync(probe, [action, String(child.pid), appId], {
      ...options,
      encoding: 'utf8',
      timeout: 10_000,
      stdio: ['ignore', 'pipe', 'inherit'],
    })
  try {
    const deadline = Date.now() + 30_000
    let status
    do {
      await delay(250)
      if (!running())
        throw Error('Resona exited during startup: ' + (child.signalCode ?? child.exitCode))
      const window = inspect('window')
      if (window.error) throw window.error
      status = window.status
    } while (status !== 0 && Date.now() < deadline)
    if (status !== 0) throw Error('No GPUI window for the signed child (probe ' + status + ')')
    await delay(2000)
    if (!running()) throw Error('GPUI window did not stay open')
    const window = inspect('window')
    if (window.error) throw window.error
    const windowId = window.stdout.trim()
    if (window.status !== 0 || !/^\d+$/.test(windowId)) throw Error('GPUI window did not stay open')
    for (const name of ['native.lock', 'native-writer.lock'])
      if (!lstatSync(join(profile, name)).isFile()) throw Error('Missing isolated profile lock')
    if (
      !readlinkSync(join(profile, 'SingletonLock')).endsWith('-' + child.pid) ||
      !lstatSync(join(profile, 'SingletonSocket')).isSymbolicLink() ||
      existsSync(join(profile, 'vault')) ||
      existsSync(join(profile, 'installation.json'))
    )
      throw Error('Expected only the isolated welcome screen')
    const screenshot = join(temp, 'welcome.png')
    try {
      checkWindowText(probe, windowId, screenshot)
    } finally {
      // Only a new, empty profile on the CI runner. Never capture the desktop.
      if (process.env.GITHUB_ACTIONS === 'true' && process.env.RUNNER_TEMP && existsSync(screenshot))
        copyFileSync(screenshot, join(process.env.RUNNER_TEMP, 'gpui-welcome.png'))
    }
  } finally {
    if (running()) {
      inspect('quit')
      await Promise.race([exited, delay(3000, undefined, { ref: false })])
    }
    if (running()) {
      child.kill('SIGTERM')
      await Promise.race([exited, delay(2000, undefined, { ref: false })])
    }
    if (running()) child.kill('SIGKILL')
    await exited
  }
}

const temp = mkdtempSync(join(tmpdir(), 'resona-smoke-'))
try {
  await checkLaunch(temp)
  console.log(
    'Verified signed arm64 bundle and visible text in the isolated GPUI window:',
    productName,
    version,
  )
} finally {
  rmSync(temp, { recursive: true, force: true })
}

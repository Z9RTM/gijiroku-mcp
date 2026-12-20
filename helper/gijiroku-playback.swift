import Foundation
import CoreAudio
import AudioToolbox

func fail(_ what: String, _ status: OSStatus) -> Never {
    fputs("error \(what) status=\(status)\n", stderr)
    exit(2)
}

func check(_ status: OSStatus, _ what: String) {
    if status != noErr { fail(what, status) }
}

func uid(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> String {
    var addr = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var value: CFString = "" as CFString
    var size = UInt32(MemoryLayout<CFString>.stride)
    check(withUnsafeMutablePointer(to: &value) { AudioObjectGetPropertyData(id, &addr, 0, nil, &size, $0) }, "uid")
    return value as String
}

func defaultOutput() -> AudioObjectID {
    var addr = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var id = AudioObjectID(0)
    var size = UInt32(MemoryLayout<AudioObjectID>.size)
    check(AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &addr, 0, nil, &size, &id), "default output")
    return id
}

func nominalRate(_ id: AudioObjectID) -> Double {
    var addr = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyNominalSampleRate, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var rate = 0.0
    var size = UInt32(MemoryLayout<Double>.size)
    check(AudioObjectGetPropertyData(id, &addr, 0, nil, &size, &rate), "rate")
    return rate
}

final class Capture {
    let lock = NSLock()
    var pending: [Float] = []
    var pcm = Data()
    var phase = 0.0
    var step = 1.0
    var running = true

    func append(mono: [Float]) {
        lock.lock()
        pending.append(contentsOf: mono)
        var out = Data()
        while Int(phase) + 1 < pending.count {
            let i = Int(phase)
            let frac = Float(phase - Double(i))
            let sample = pending[i] * (1 - frac) + pending[i + 1] * frac
            var s = Int16(max(-1, min(1, sample)) * 32767).littleEndian
            withUnsafeBytes(of: &s) { out.append(contentsOf: $0) }
            phase += step
        }
        let drop = Int(phase)
        if drop > 0 {
            pending.removeFirst(min(drop, pending.count))
            phase -= Double(drop)
        }
        pcm.append(out)
        lock.unlock()
    }

    func take() -> Data {
        lock.lock()
        let out = pcm
        pcm = Data()
        lock.unlock()
        return out
    }
}

signal(SIGPIPE, SIG_IGN)
setvbuf(stdout, nil, _IONBF, 0)

let capture = Capture()
let outputID = defaultOutput()
var clockProc: AudioDeviceIOProcID?
let clockBlock: AudioDeviceIOBlock = { _, _, _, _, _ in }
check(AudioDeviceCreateIOProcIDWithBlock(&clockProc, outputID, nil, clockBlock), "clock ioproc")
check(AudioDeviceStart(outputID, clockProc), "clock start")

let desc = CATapDescription(stereoGlobalTapButExcludeProcesses: [])
desc.name = "gijiroku-playback"
desc.isPrivate = true
desc.muteBehavior = CATapMuteBehavior.unmuted
var tapID = AudioObjectID(0)
check(AudioHardwareCreateProcessTap(desc, &tapID), "create tap")

let aggDesc: [String: Any] = [
    kAudioAggregateDeviceNameKey: "gijiroku-playback",
    kAudioAggregateDeviceUIDKey: UUID().uuidString,
    kAudioAggregateDeviceMainSubDeviceKey: uid(outputID, kAudioDevicePropertyDeviceUID),
    kAudioAggregateDeviceIsPrivateKey: true,
    kAudioAggregateDeviceIsStackedKey: false,
    kAudioAggregateDeviceTapAutoStartKey: true,
    kAudioAggregateDeviceTapListKey: [[
        kAudioSubTapUIDKey: uid(tapID, kAudioTapPropertyUID),
        kAudioSubTapDriftCompensationKey: true
    ]]
]
var aggID = AudioObjectID(0)
check(AudioHardwareCreateAggregateDevice(aggDesc as CFDictionary, &aggID), "create aggregate")
let srcHz = nominalRate(aggID)
capture.step = srcHz / 16000.0

var proc: AudioDeviceIOProcID?
let block: AudioDeviceIOBlock = { _, inInputData, _, _, _ in
    let abl = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: inInputData))
    guard let buf = abl.first, let data = buf.mData else { return }
    let channels = max(Int(buf.mNumberChannels), 1)
    let frames = Int(buf.mDataByteSize) / (MemoryLayout<Float>.size * channels)
    let samples = data.assumingMemoryBound(to: Float.self)
    var mono = [Float](repeating: 0, count: frames)
    for i in 0..<frames {
        var sum: Float = 0
        for c in 0..<channels { sum += samples[i * channels + c] }
        mono[i] = sum / Float(channels)
    }
    capture.append(mono: mono)
}
check(AudioDeviceCreateIOProcIDWithBlock(&proc, aggID, nil, block), "ioproc")
check(AudioDeviceStart(aggID, proc), "start")
fputs("capturing private tap at \(srcHz) Hz\n", stderr)

let writer = Thread {
    let stdout = FileHandle.standardOutput
    while true {
        let chunk = capture.take()
        if !chunk.isEmpty {
            stdout.write(chunk)
            continue
        }
        capture.lock.lock()
        let done = !capture.running
        capture.lock.unlock()
        if done { break }
        Thread.sleep(forTimeInterval: 0.01)
    }
}
writer.start()

let stop = DispatchSemaphore(value: 0)
signal(SIGTERM, SIG_IGN)
let term = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .global())
term.setEventHandler { stop.signal() }
term.resume()
DispatchQueue.global().async {
    _ = FileHandle.standardInput.readDataToEndOfFile()
    stop.signal()
}
stop.wait()

AudioDeviceStop(aggID, proc)
if let proc { AudioDeviceDestroyIOProcID(aggID, proc) }
AudioHardwareDestroyAggregateDevice(aggID)
AudioHardwareDestroyProcessTap(tapID)
AudioDeviceStop(outputID, clockProc)
if let clockProc { AudioDeviceDestroyIOProcID(outputID, clockProc) }
capture.lock.lock()
capture.running = false
capture.lock.unlock()
while writer.isExecuting { Thread.sleep(forTimeInterval: 0.01) }
let rest = capture.take()
if !rest.isEmpty { FileHandle.standardOutput.write(rest) }

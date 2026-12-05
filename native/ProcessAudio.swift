// Audio-only Core Audio taps, loaded inside the GUI process. No screen APIs or helper process.
import AppKit
import CoreAudio
import Darwin

typealias AudioCallback = @convention(c) (UnsafePointer<Float>?, UInt32, UnsafeMutableRawPointer?) -> Void

private func property<T: BitwiseCopyable>(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, into value: inout T) throws {
    var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var size = UInt32(MemoryLayout<T>.size)
    let status = AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value)
    if status != noErr { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
}

private func audioProcesses() throws -> [AudioObjectID] {
    var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyProcessObjectList, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var size: UInt32 = 0
    var status = AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size)
    guard status == noErr else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    var ids = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
    status = ids.withUnsafeMutableBytes { AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, $0.baseAddress!) }
    guard status == noErr else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    return ids
}

private func parentPID(_ pid: pid_t) -> pid_t {
    var info = proc_bsdinfo()
    let size = Int32(MemoryLayout<proc_bsdinfo>.size)
    guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size else { return 0 }
    return pid_t(info.pbi_ppid)
}

private func processes(for bundle: String) throws -> [AudioObjectID] {
    let roots = Set(NSRunningApplication.runningApplications(withBundleIdentifier: bundle).map(\.processIdentifier))
    guard !roots.isEmpty else { throw NSError(domain: "VARA Audio", code: 1, userInfo: [NSLocalizedDescriptionKey: "Open the selected browser/application and start its receiver audio first."]) }
    return try audioProcesses().filter { id in
        var pid: pid_t = 0
        guard (try? property(id, kAudioProcessPropertyPID, into: &pid)) != nil else { return false }
        // Include browser audio subprocesses, not only the browser's main PID.
        var seen = Set<pid_t>()
        while pid > 1 && seen.insert(pid).inserted {
            if roots.contains(pid) { return true }
            pid = parentPID(pid)
        }
        return false
    }
}

@available(macOS 14.2, *)
private final class ReceiverTap {
    var tap: AudioObjectID = 0
    var aggregate: AudioObjectID = 0
    var io: AudioDeviceIOProcID?
    var rate: Double = 0
    var started = false

    init(bundle: String) throws {
        let description: CATapDescription
        if bundle.isEmpty {
            description = CATapDescription(monoGlobalTapButExcludeProcesses: [])
        } else {
            let ids = try processes(for: bundle)
            guard !ids.isEmpty else { throw NSError(domain: "VARA Audio", code: 2, userInfo: [NSLocalizedDescriptionKey: "No audio process found for this application. Start browser audio playback, then Start RX."]) }
            description = CATapDescription(monoMixdownOfProcesses: ids)
        }
        description.name = "VARA by Ear receive-only audio"
        description.uuid = UUID()
        description.isPrivate = true
        description.muteBehavior = .unmuted
        try check(AudioHardwareCreateProcessTap(description, &tap), "Create audio tap")
        do {
            var format = AudioStreamBasicDescription()
            try property(tap, kAudioTapPropertyFormat, into: &format)
            guard format.mFormatID == kAudioFormatLinearPCM,
                  format.mFormatFlags & kAudioFormatFlagIsFloat != 0,
                  format.mBitsPerChannel == 32, format.mChannelsPerFrame == 1 else {
                throw NSError(domain: "VARA Audio", code: 3, userInfo: [NSLocalizedDescriptionKey: "Audio tap did not provide mono float32 audio."])
            }
            rate = format.mSampleRate
            let spec: [String: Any] = [
                kAudioAggregateDeviceNameKey: "VARA by Ear RX",
                kAudioAggregateDeviceUIDKey: UUID().uuidString,
                kAudioAggregateDeviceIsPrivateKey: true,
                kAudioAggregateDeviceTapAutoStartKey: true,
                kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString,
                                                  kAudioSubTapDriftCompensationKey: true]]
            ]
            try check(AudioHardwareCreateAggregateDevice(spec as CFDictionary, &aggregate), "Create audio input")
        } catch {
            if tap != 0 { AudioHardwareDestroyProcessTap(tap); tap = 0 }
            throw error
        }
    }
    func check(_ status: OSStatus, _ action: String) throws {
        if status != noErr { throw NSError(domain: "VARA Audio", code: Int(status), userInfo: [NSLocalizedDescriptionKey: "\(action) failed (\(status)). Check this app's System Audio Recording permission."]) }
    }
    func start(callback: @escaping AudioCallback, context: UnsafeMutableRawPointer?) -> OSStatus {
        let status = AudioDeviceCreateIOProcIDWithBlock(&io, aggregate, nil) { _, input, _, _, _ in
            // This private aggregate contains only the mono tap, with no hardware input.
            for buffer in UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input)) {
                guard let data = buffer.mData else { continue }
                callback(data.assumingMemoryBound(to: Float.self), buffer.mDataByteSize / 4, context)
            }
        }
        if status != noErr { return status }
        let result = AudioDeviceStart(aggregate, io)
        started = result == noErr
        return result
    }
    deinit {
        if started { AudioDeviceStop(aggregate, io) }
        if let io { AudioDeviceDestroyIOProcID(aggregate, io) }
        if aggregate != 0 { AudioHardwareDestroyAggregateDevice(aggregate) }
        if tap != 0 { AudioHardwareDestroyProcessTap(tap) }
    }
}

@_cdecl("vara_audio_api_version")
public func apiVersion() -> Int32 { 1 }

@_cdecl("vara_audio_create")
public func create(_ bundle: UnsafePointer<CChar>, _ messageBuffer: UnsafeMutablePointer<CChar>, _ capacity: Int32) -> UnsafeMutableRawPointer? {
    guard #available(macOS 14.2, *) else {
        let message = "Audio-only browser capture requires macOS 14.2 or later."
        message.withCString { _ = strlcpy(messageBuffer, $0, Int(capacity)) }
        return nil
    }
    do { return Unmanaged.passRetained(try ReceiverTap(bundle: String(cString: bundle))).toOpaque() }
    catch {
        error.localizedDescription.withCString { _ = strlcpy(messageBuffer, $0, Int(capacity)) }
        return nil
    }
}

@_cdecl("vara_audio_sample_rate")
public func sampleRate(_ handle: UnsafeMutableRawPointer) -> Double {
    if #available(macOS 14.2, *) { return Unmanaged<ReceiverTap>.fromOpaque(handle).takeUnretainedValue().rate }
    return 0
}

@_cdecl("vara_audio_start")
public func start(_ handle: UnsafeMutableRawPointer, _ callback: @escaping @convention(c) (UnsafePointer<Float>?, UInt32, UnsafeMutableRawPointer?) -> Void, _ context: UnsafeMutableRawPointer?) -> Int32 {
    if #available(macOS 14.2, *) { return Unmanaged<ReceiverTap>.fromOpaque(handle).takeUnretainedValue().start(callback: callback, context: context) }
    return -1
}

@_cdecl("vara_audio_destroy")
public func destroy(_ handle: UnsafeMutableRawPointer) {
    if #available(macOS 14.2, *) { Unmanaged<ReceiverTap>.fromOpaque(handle).release() }
}

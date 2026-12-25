// The Mac's Bluetooth side of the measurements: pairs with the box and passes commands to
// its home channel. An application of its own, since macOS asks the permission for one.
// It reads one command per line on a local socket: status, pair, connect, disconnect,
// send <hex>, quit.
import AppKit
import IOBluetooth

let homeChannel: BluetoothL2CAPPSM = 0x1001

final class Link: NSObject, IOBluetoothL2CAPChannelDelegate, IOBluetoothDevicePairDelegate {
    private let device: IOBluetoothDevice
    private var channel: IOBluetoothL2CAPChannel?
    private var isOpen = false
    private var answer: Data?
    private var paired: IOReturn?

    init(device: IOBluetoothDevice) { self.device = device }

    func obey(_ line: String) -> String {
        let words = line.split(separator: " ").map(String.init)
        switch words.first {
        case "status":
            return "paired \(device.isPaired()) connected \(device.isConnected()) home \(isOpen)"
        case "pair": return pair()
        case "connect": return result(device.openConnection())
        case "disconnect":
            close()
            return result(device.closeConnection())
        case "send":
            guard words.count == 2, let bytes = Data(hex: words[1]) else { return "error bad bytes" }
            return send(bytes)
        default: return "error unknown command"
        }
    }

    /// The key kept with the original firmware is not known to ours: forgets it first.
    private func pair() -> String {
        close()
        if device.isPaired(), device.responds(to: Selector(("remove"))) {
            device.perform(Selector(("remove")))
            wait(1) { false }
        }
        guard let pairing = IOBluetoothDevicePair(device: device) else { return "error no pairing" }
        pairing.delegate = self
        paired = nil
        let started = pairing.start()
        guard started == kIOReturnSuccess else { return result(started) }
        wait(30) { self.paired != nil }
        pairing.stop()
        return paired.map(result) ?? "error the pairing takes too long"
    }

    private func send(_ bytes: Data) -> String {
        if !isOpen {
            var opened: IOBluetoothL2CAPChannel?
            let status = device.openL2CAPChannelSync(&opened, withPSM: homeChannel, delegate: self)
            guard status == kIOReturnSuccess, let opened else { return result(status) }
            channel = opened
            wait(5) { self.isOpen }
            guard isOpen else { return "error the home channel does not open" }
        }
        answer = nil
        var bytes = [UInt8](bytes)
        let status = channel?.writeSync(&bytes, length: UInt16(bytes.count)) ?? kIOReturnNotOpen
        guard status == kIOReturnSuccess else { return result(status) }
        wait(3) { self.answer != nil }
        return answer.map { "ok " + $0.map { String(format: "%02x", $0) }.joined() } ?? "error no answer"
    }

    private func close() {
        channel?.close()
        (channel, isOpen) = (nil, false)
    }

    private func result(_ status: IOReturn) -> String {
        status == kIOReturnSuccess ? "ok" : String(format: "error %08x", UInt32(bitPattern: status))
    }

    func l2capChannelOpenComplete(_ channel: IOBluetoothL2CAPChannel!, status error: IOReturn) {
        isOpen = error == kIOReturnSuccess
    }
    func l2capChannelClosed(_ channel: IOBluetoothL2CAPChannel!) { (self.channel, isOpen) = (nil, false) }
    func l2capChannelData(_ channel: IOBluetoothL2CAPChannel!, data: UnsafeMutableRawPointer!, length: Int) {
        answer = Data(bytes: data, count: length)
    }
    func devicePairingFinished(_ sender: Any!, error: IOReturn) { paired = error }
    func devicePairingUserConfirmationRequest(_ sender: Any!, numericValue: BluetoothNumericValue) {
        (sender as? IOBluetoothDevicePair)?.replyUserConfirmation(true)
    }
}

extension Data {
    init?(hex: String) {
        guard hex.count % 2 == 0 else { return nil }
        self.init()
        var rest = Substring(hex)
        while !rest.isEmpty {
            guard let byte = UInt8(rest.prefix(2), radix: 16) else { return nil }
            append(byte)
            rest = rest.dropFirst(2)
        }
    }
}

/// Lets Bluetooth work until `done`.
func wait(_ seconds: Double, until done: () -> Bool) {
    let deadline = Date(timeIntervalSinceNow: seconds)
    while !done(), Date() < deadline { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
}

func listen(at path: String) -> Int32 {
    unlink(path)
    let server = socket(AF_UNIX, SOCK_STREAM, 0)
    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: path.utf8.prefix($0.count - 1)) }
    let size = socklen_t(MemoryLayout<sockaddr_un>.size)
    umask(0o077)
    let bound = withUnsafePointer(to: &address) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(server, $0, size) }
    }
    guard bound == 0, Darwin.listen(server, 1) == 0 else { fatalError("no socket at \(path)") }
    _ = fcntl(server, F_SETFL, O_NONBLOCK)
    return server
}

guard CommandLine.arguments.count == 3 else { fatalError("usage: link <socket> <address>") }
NSApplication.shared.setActivationPolicy(.accessory)
let server = listen(at: CommandLine.arguments[1])
let known = (IOBluetoothDevice.pairedDevices() as? [IOBluetoothDevice] ?? [])
    .first { ($0.name ?? "").lowercased().contains(CommandLine.arguments[2].lowercased()) }
guard let device = known ?? IOBluetoothDevice(addressString: CommandLine.arguments[2]) else { fatalError("no such device") }
let link = Link(device: device)

while true {
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02))
    let client = accept(server, nil, nil)
    guard client >= 0 else { continue }
    _ = fcntl(client, F_SETFL, 0)
    var buffer = [UInt8](repeating: 0, count: 256)
    let count = max(0, read(client, &buffer, buffer.count))
    let line = String(decoding: buffer[..<count], as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    let answer = line == "quit" ? "ok" : link.obey(line)
    _ = (answer + "\n").withCString { write(client, $0, strlen($0)) }
    close(client)
    if line == "quit" { unlink(CommandLine.arguments[1]); exit(0) }
}

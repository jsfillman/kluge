import Cocoa

// The status item. It shows what `kluge menu` prints and changes no run.
// See docs/spec/desktop.md.

let app = NSApplication.shared
app.setActivationPolicy(.accessory)

let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
item.button?.title = "kluge 0"

/// A program beside this one in the bundle. An app started from Finder
/// has no shell PATH, so nothing is looked up there.
func bundled(_ name: String) -> URL {
    let here = Bundle.main.executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0])
    return here.deletingLastPathComponent().appendingPathComponent(name)
}

func menuText() -> String {
    let task = Process()
    task.executableURL = bundled("kluge")
    task.arguments = ["menu"]
    let pipe = Pipe()
    task.standardOutput = pipe
    task.standardError = FileHandle.nullDevice
    do {
        try task.run()
    } catch {
        return "kluge 0"
    }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    task.waitUntilExit()
    let text = String(data: data, encoding: .utf8) ?? ""
    return text.isEmpty ? "kluge 0" : text
}

func show(_ text: String) {
    let lines = text.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
    item.button?.title = lines.first ?? "kluge 0"
    let menu = NSMenu()
    for line in lines.dropFirst() {
        menu.addItem(NSMenuItem(title: line, action: nil, keyEquivalent: ""))
    }
    if lines.count > 1 {
        menu.addItem(NSMenuItem.separator())
    }
    menu.addItem(NSMenuItem(title: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
    item.menu = menu
}

func refresh() {
    DispatchQueue.global(qos: .utility).async {
        let text = menuText()
        DispatchQueue.main.async {
            show(text)
        }
    }
}

show("kluge 0")
refresh()
Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { _ in
    refresh()
}
app.run()

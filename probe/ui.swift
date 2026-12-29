import AppKit
import CoreGraphics
let a = CommandLine.arguments
func n(_ i: Int) -> Double { Double(a[i])! }
func post(_ e: CGEvent?) { e!.post(tap: .cghidEventTap); usleep(20000) }
let here = CGEvent(source: nil)!.location
switch a[1] {
case "windows":
  let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
  for w in list where (w["kCGWindowOwnerPID"] as! Int) == Int(a[2])! { print(w["kCGWindowLayer"]!, w["kCGWindowBounds"]!) }
case "click":
  let p = CGPoint(x: n(2), y: n(3))
  post(CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: .left))
  post(CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: p, mouseButton: .left))
  post(CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: p, mouseButton: .left))
case "move":
  for _ in 0..<20 {
    let e = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: here, mouseButton: .left)!
    e.setIntegerValueField(.mouseEventDeltaX, value: Int64(a[2])!)
    e.setIntegerValueField(.mouseEventDeltaY, value: Int64(a[3])!)
    post(e)
  }
case "key":  // code, hold ms, flags...
  let flags = CGEventFlags(rawValue: a.count > 4 ? UInt64(a[4])! : 0)
  let down = CGEvent(keyboardEventSource: nil, virtualKey: UInt16(a[2])!, keyDown: true)!
  down.flags = flags; post(down); usleep(UInt32(a[3])! * 1000)
  let up = CGEvent(keyboardEventSource: nil, virtualKey: UInt16(a[2])!, keyDown: false)!
  up.flags = flags; post(up)
case "where": print("pointer", here)
case "quit": print("asked", NSRunningApplication(processIdentifier: Int32(a[2])!)?.terminate() as Any)
case "front": print("activated", NSRunningApplication(processIdentifier: Int32(a[2])!)?.activate(options: []) as Any, "front:", NSWorkspace.shared.frontmostApplication?.processIdentifier as Any)
case "mode":
  let d = CGMainDisplayID(), now = CGDisplayCopyDisplayMode(d)!
  print("now", now.width, now.height, now.pixelWidth, now.pixelHeight)
  let all = CGDisplayCopyAllDisplayModes(d, [kCGDisplayShowDuplicateLowResolutionModes: true] as CFDictionary) as! [CGDisplayMode]
  let want2x = a[2] == "2x"
  for m in all where (m.pixelWidth > m.width) == want2x && m.isUsableForDesktopGUI() && m.width >= 1000 {
    print("set", m.width, m.height, m.pixelWidth, CGDisplaySetDisplayMode(d, m, nil).rawValue); 
    if a.count > 3 { sleep(UInt32(a[3])!) } // The mode lasts as long as this program.
    break
  }
default: exit(2)
}

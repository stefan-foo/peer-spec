import AppKit

/// Compiled CLI regression for repeatable, validated native outline requests.
@main
struct OutlineRequestDriver {
    static func main() {
        let first = OutlineRequest(id: 1, anchor: "h-42")
        let repeated = OutlineRequest(id: 2, anchor: "h-42")
        let markdown = OutlineRequest(id: 3, anchor: "md-café")

        guard first != nil, repeated != nil, first != repeated, markdown != nil else {
            fatalError("outline requests must preserve repeated actions and safe Markdown aliases")
        }
        guard OutlineRequest(id: 4, anchor: "h-unsafe") == nil,
              OutlineRequest(id: 5, anchor: "md-a%20b") == nil else {
            fatalError("outline requests must reject non-DOM anchor syntax")
        }
        print("REPEAT_OUTLINE_REQUEST=PASS")
    }
}

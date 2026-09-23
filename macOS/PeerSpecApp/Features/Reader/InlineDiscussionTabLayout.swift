/// Saved presentation choice for threads attached to one rendered source block.
enum InlineDiscussionTabLayout: String, CaseIterable, Identifiable {
    case arrows
    case wrap

    var id: Self { self }

    var title: String {
        switch self {
        case .arrows: "Scroll with arrows"
        case .wrap: "Wrap into rows"
        }
    }
}

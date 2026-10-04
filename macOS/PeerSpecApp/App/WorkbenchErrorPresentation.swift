import Foundation

/// Extracts core diagnostics for native presentation without exposing generated FFI enum syntax.
enum WorkbenchErrorPresentation {
    static func describe(_ error: Error) -> String {
        if let workbenchError = error as? WorkbenchError {
            switch workbenchError {
            case let .InvalidInput(message), let .Unavailable(message),
                 let .Conflict(message), let .Limit(message),
                 let .Storage(message), let .Io(message),
                 let .InvalidEncoding(message), let .RecoveryRequired(message), let .NotFound(message):
                return message
            case let .StoreRefused(_, message):
                return message
            }
        }
        if let localized = error as? LocalizedError, let description = localized.errorDescription {
            return description
        }
        return String(describing: error)
    }
}

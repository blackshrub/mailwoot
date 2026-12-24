// Writes the draft of an answer with the language model that comes with macOS. Apple lets only Swift reach it, so this is a small program of its own:
// it starts for one draft and ends with it. tools/mac/tour.sh and tools/mac/release.sh build it on a Mac, because it needs Xcode.
//
// Standard input has the mail, what the model is, and what it is asked, with a zero byte between them. The draft goes to standard output while it grows,
// and a zero byte there takes back what came before it. It ends with 3 and writes nothing when the draft is not for this model: Apple Intelligence is
// off or not here, it does not know the language of the mail, or it refuses. The app asks its other model then.
import Foundation
import FoundationModels
import NaturalLanguage

/// The language of a text, when it is clear.
func language(of text: some StringProtocol) -> Locale? {
    let reader = NLLanguageRecognizer()
    reader.processString(String(text))
    guard let (best, sure) = reader.languageHypotheses(withMaximum: 1).first, sure >= 0.6 else { return nil }
    return Locale(identifier: best.rawValue)
}

let parts = FileHandle.standardInput.readDataToEndOfFile().split(separator: 0, omittingEmptySubsequences: false).map { String(decoding: $0, as: UTF8.self) }
let model = SystemLanguageModel.default
// The newest words stand first in a mail. When they are too few to tell, what they answer is read with them.
guard parts.count == 3, model.isAvailable, let spoken = language(of: parts[0].prefix(400)) ?? language(of: parts[0]), model.supportsLocale(spoken) else { exit(3) }

var written: [UInt8] = []
do {
    // The language is named in English, as the rest of what the model is asked. A byte of one stands in its place.
    let named = Locale(identifier: "en").localizedString(forLanguageCode: spoken.identifier) ?? "the language of the mail"
    let said = parts.map { $0.replacingOccurrences(of: "\u{1}", with: named) }
    let session = LanguageModelSession(model: model, instructions: said[1])
    for try await part in session.streamResponse(to: said[2], options: GenerationOptions(temperature: 0.2)) {
        let text = Array(part.content.utf8)
        // A text that changed before its end is sent again from its beginning.
        let more = text.starts(with: written) ? Data(text.dropFirst(written.count)) : Data([0] + text)
        try FileHandle.standardOutput.write(contentsOf: more)
        written = text
    }
} catch {
    exit(written.isEmpty ? 3 : 1)
}
exit(written.isEmpty ? 3 : 0)

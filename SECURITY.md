# Security

## Report a hole

Use the [private form of GitHub](https://github.com/blackshrub/mailwoot/security/advisories/new). Only you and the maintainers can read what you write there. Please do not open an issue for it, because everybody can read those.

Tell us what somebody could do with it, and how to see it happen. A small mail file (`.eml`) or HTML file that shows it helps most. Take out real names, addresses and links first. Test with your own accounts only.

We answer in that form, tell you when it is fixed, and name you in the notes of the release if you like.

## What matters most

- A mail that runs code, reads a file of the Mac, or sends something out when it is opened
- A mail that brings the app down each time it is opened, so that nobody can get past it
- A sign-in or a key that leaves the Keychain, or that ends up in a log
- A false sender that the app shows as a real one
- A mail that is lost, changed or sent twice

For one minute, this breaks mails at random and hands them to the readers of the engine. A mail that gets through its checks is worth a report too.

```sh
cargo run --release -p trial -- fuzz 60 1
```

## Which version

The newest release. Mailwoot gets new versions by itself, so a fix goes out as a release, and we do not repair older ones.

# Kashton changelog

## 0.1.4

### Fixed on macOS

- Clicking the Kashton menu bar icon now opens the menu on the current display when another app is in full screen. The other app keeps focus and stays in its Space.
- The main window keeps its Dock icon. Choose Show Kashton to bring it forward.

### Added on macOS and Windows

- Enable GFWList under Rules → GFWList to route matching domains through a policy group. It is off by default. Choose a group or follow the active subscription’s primary group.
- Choose a trusted source and update it manually or on a schedule. The default interval is six hours. If an update fails, Kashton keeps the last working list.
- Kashton reads Base64 and plain-text AutoProxy lists. Earlier subscription rules and custom direct domains keep priority. Exceptions continue to the next rule. Configure shows how many entries could not be converted.

### Upgrading

If you previously entered a recognized GFWList URL under Direct domain rule set, Kashton prefills it in the new section. Enable GFWList to complete the move after the first successful update.

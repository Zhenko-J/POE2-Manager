# Contributing

Bug reports, corrections of a translation and changes are welcome.

**Report a bug.** Open an issue with what you did, what you expected and what you saw. For an item read wrongly, paste its text
(Ctrl+C on the item in the game) and say the language of your game. Remove your account name from what you paste.

**Propose a change.** Build and test as [`docs/development.md`](docs/development.md) says, then open a pull request against
`main`. Four rules are not up for discussion in a pull request, each has its reasons in [`docs/adr`](docs/adr):

- Path of Building 2 computes; no formula of the game is written here (ADR-0001).
- Nothing is ever done in the player's place: no trade, no click, no timer (ADR-0002).
- No picture of the game (ADR-0007) and no affix chance (ADR-0010) in the repository.
- No code or data copied from another project without a licence that allows it, named in the pull request.

What you send is published under the [MIT licence](LICENSE) of the project.

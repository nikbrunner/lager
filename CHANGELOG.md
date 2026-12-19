# Changelog

## [0.5.1](https://github.com/nikbrunner/lager/compare/v0.5.0...v0.5.1) (2026-12-19)


### Highlights

This release reworks the documentation, changes which downloads lager ships and fixes one bug in `lager create`.

#### Documentation

- The [README](https://github.com/nikbrunner/lager/blob/v0.5.1/README.md) explains lager through its two parts, the list of your repositories and the folder they live in. The [tutorial](https://github.com/nikbrunner/lager/blob/v0.5.1/docs/tutorials/first-repository.md) is reworked for newcomers too.
- The [TUI reference](https://github.com/nikbrunner/lager/blob/v0.5.1/docs/reference/tui.md) lists every key of `lager tui` on a page of its own.
- Two new guides show how to [set up a new machine](https://github.com/nikbrunner/lager/blob/v0.5.1/docs/how-to/new-machine.md) and how to [manage repositories on GitHub](https://github.com/nikbrunner/lager/blob/v0.5.1/docs/how-to/github-repositories.md).

#### Downloads

Releases have two archives: Linux on x86_64, and macOS on Apple silicon. On an Intel Mac or ARM Linux, build lager with Cargo:

```sh
cargo install --git https://github.com/nikbrunner/lager --locked
```

#### Important fixes

- `lager create a/b/c --local` refuses the name and creates nothing. In 0.5.0 it created `b/c`.

### Bug Fixes

* refuse a name with three segments in create --local ([0ccd117](https://github.com/nikbrunner/lager/commit/0ccd117779e40a32ea0a9fcf1404fad470406184))


### Miscellaneous Chores

* release 0.5.1 ([8ab8a9a](https://github.com/nikbrunner/lager/commit/8ab8a9ad4b62a24472f96e8270658e87bed4c62c))

## [0.5.0](https://github.com/nikbrunner/lager/compare/v0.1.1...v0.5.0) (2026-12-19)


### Highlights

#### All your repositories on one screen

`lager tui` opens the inventory: every repository under your root, registered or not, with its branch and its uncommitted changes. You search it as in fzf, filter it, and act on the selected row or on several marked ones. Clone, register, create and delete all work from here, and `Ctrl+p` finds any action by name.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/nikbrunner/lager/v0.5.0/docs/assets/changelog/0.5.0-inventory-dark.webp">
  <img alt="Searching the inventory, inspecting a repository and filtering for uncommitted changes" src="https://raw.githubusercontent.com/nikbrunner/lager/v0.5.0/docs/assets/changelog/0.5.0-inventory-light.webp">
</picture>

It opens from what the last run saw while it scans again. With `--remote`, it also lists what your providers have and you have not cloned yet. You can bind every action to your own keys in the [configuration](https://github.com/nikbrunner/lager/blob/v0.5.0/docs/reference/config.md).

Before a delete loses local work, lager lists what would be lost and asks. From that question you can open [lazygit](https://github.com/jesseduffield/lazygit) and save the work first.

#### Worktrees

Work in several branches of a repository at once. Lager puts each worktree next to the checkout, and names it after the branch when you give no name:

```sh
lager worktree add org/project hotfix
lager worktree add org/project --branch origin/feat/search-filters --fetch
lager worktree remove ~/repos/org/project.worktrees/hotfix
```

In the inventory, `w` lists a repository's worktrees and branches and creates new ones from them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/nikbrunner/lager/v0.5.0/docs/assets/changelog/0.5.0-worktrees-dark.webp">
  <img alt="Creating a worktree from a remote branch in the inventory" src="https://raw.githubusercontent.com/nikbrunner/lager/v0.5.0/docs/assets/changelog/0.5.0-worktrees-light.webp">
</picture>

#### Terminal sessions in Rex

Press Enter on a repository or a worktree, and lager opens it in [Rex](https://www.superlogical.com/) with your tabs and panes. The next time, it takes you back to the same session. The [sessions guide](https://github.com/nikbrunner/lager/blob/v0.5.0/docs/how-to/sessions.md) shows the `[session]` section this needs.

```sh
lager session open org/project
lager worktree add org/project hotfix --open-session
```

#### Create and manage GitHub repositories

`lager create` makes a repository on GitHub and checks it out. With `--from` it publishes a local one, and with `--local` it only runs `git init` in the right place. You can also rename, archive, delete, or change the visibility of a repository:

```sh
lager create org/new --readme --gitignore Rust --license mit --register
lager rename github.com/org/project project-cli
lager visibility github.com/org/project public
lager remove github.com/org/project --remote
```

Lager changes nothing on GitHub until you allow each kind of change in the configuration:

```toml
[providers."github.com"]
preset = "github"
remote_actions = ["create", "rename", "archive", "visibility", "delete"]
```

#### A guide for coding agents

`lager skill` prints a usage guide that matches the installed version, and `lager skill install` adds the skill that points your agent to it.

#### Important fixes

- `add` and `ensure` clone IDs such as `bitbucket.example.com/team/project` with the provider's `ssh_user` and `ssh_port`. A Bitbucket Data Center on port 7999 no longer fails on port 22.
- `lager remove` without a repository opens its picker without inspecting every checkout first, which hung on large roots.
- `lager remove` no longer needs `--force` for a checkout whose only loss is ignored files, such as build output. It prints `this is lost: ignored files`. An ignored `.env` goes with them, so copy it first if you still need it.
- Commands that would open a picker exit with `2` when there is no terminal, so a script no longer hangs.

#### Upgrading from 0.1

`lager list` prints a table with a header, where 0.1 printed tab-separated lines. It also shows repositories that are not registered; add `--registered` to leave them out. Scripts should read `--json`.

```diff
-github.com/org/project	cloned	/home/me/repos/org/project
+repository  owner  local                branch  status  registration
+project     org    ~/repos/org/project  main    clean   explicit
```

`lager list --json` has schema version 2, described in the [status JSON reference](https://github.com/nikbrunner/lager/blob/v0.5.0/docs/reference/status-json.md).

```diff
-{"schema_version":1,"repositories":[{"state":"cloned","destination":"…"}],"provider_errors":[]}
+{"schema_version":2,"complete":true,"rows":[{"checkout":"cloned","found_path":"…"}],"problems":[]}
```

In the Rust library, `Command::List` and `ListArgs` are now `Command::Status` and `StatusArgs`.

```diff
-Command::List(ListArgs { .. })
+Command::Status(StatusArgs { .. })
```

The other breaking changes below only affect builds from `main` after 0.1.1.

### ⚠ BREAKING CHANGES

* lager add drops --create, --public, --description and --from. Use lager create instead.
* remove the action menu in favour of keys and the palette
* the library's worktree API changes. WorktreeGit gains remote_branch_exists, upstream, ahead_behind, add_tracking, fetch, last_fetch and branch_refs. AddRequest.name is an Option, AddPlan gains upstream and name, BranchChoice gains Remote and AddError gains BranchExists, and request_named is removed. worktree add --json is schema_version 2. The popup's New tab refuses a name whose branch exists instead of checking that branch out.
* worktree_root is removed. A config that sets it fails to load and names the matching worktree_path template.
* list and ls print the status table and JSON schema 2 in place of the tab-separated declaration lines and schema 1. The library's Command::List and ListArgs are Command::Status and StatusArgs.
* start the interactive screen with lager tui

### Features

* add --close-session to lager remove and its Delete popup ([1e66f97](https://github.com/nikbrunner/lager/commit/1e66f977945b0332d660e05c2812b04c7e728ca5))
* add --no-clone to lager create ([0a4b94f](https://github.com/nikbrunner/lager/commit/0a4b94fef90dd081a1b4e89a82711878ad1d5389)), closes [#40](https://github.com/nikbrunner/lager/issues/40)
* add a repository from the inventory by reference ([36a4d8a](https://github.com/nikbrunner/lager/commit/36a4d8a5774259b7c5593786d66931a62f1e7c20))
* add a worktree from a remote branch and derive its name ([c7f4f51](https://github.com/nikbrunner/lager/commit/c7f4f512f0d701dd3e108d2bef501f09cabd5996))
* add lager create and remove add --create ([6740824](https://github.com/nikbrunner/lager/commit/6740824f5f2a1c2295fdeb304e6b5bff45bd55f2)), closes [#40](https://github.com/nikbrunner/lager/issues/40)
* add marks, the grouped action menu, copy and session problems ([1e9b89e](https://github.com/nikbrunner/lager/commit/1e9b89e63e27a3531eabb4fe1357ac61a83789ce))
* add two new skills ([08ab33d](https://github.com/nikbrunner/lager/commit/08ab33d8437d3ee24d1c3d07180165ee23a587f0))
* add worktree list, add and remove commands ([0f1157a](https://github.com/nikbrunner/lager/commit/0f1157ad648e110a0a33d630b654a295dcaab81a))
* archive and change visibility of GitHub repositories ([237ad19](https://github.com/nikbrunner/lager/commit/237ad191f6b17f02347ac95e9ff70a6d212b7830))
* bind every inventory action through the configurable key maps ([349f618](https://github.com/nikbrunner/lager/commit/349f6188cd713f021be97b45882b62e8b7641dc7))
* bring the inventory screen onto the canvas look ([8e5134e](https://github.com/nikbrunner/lager/commit/8e5134e32cb1cd93adc1190a6062d131aa178bb5))
* check out, create and delete branches from the branch tabs ([baed542](https://github.com/nikbrunner/lager/commit/baed542d92ba45d04790e2ef5eb104e5cee0098d))
* clone from the inventory with a native terminal handoff ([b538a98](https://github.com/nikbrunner/lager/commit/b538a987cf80fe79318aa92bc4f1d165d88edfd3))
* close the session of a checkout that is gone ([4bfcd0d](https://github.com/nikbrunner/lager/commit/4bfcd0d2ed823881e7a995d8e1a8efc0a7f060e3))
* configure the worktree path with a worktree_path template ([c91d6bd](https://github.com/nikbrunner/lager/commit/c91d6bd1057667ed18358e749b5aa4620e5e509e))
* create a GitHub repository with lager add --create ([7815e9c](https://github.com/nikbrunner/lager/commit/7815e9c06fdf5c34a5924c988ccf7d6f2d966578))
* create a repository from the inventory, local-only included ([da393ed](https://github.com/nikbrunner/lager/commit/da393ed01a4c3a5c4d36c820cabb340a047ed990))
* delete a checkout, registration or GitHub repository from one d popup ([f12b085](https://github.com/nikbrunner/lager/commit/f12b0854ac9cd4c4deb6fea34ab0fb7d7ab055e6))
* delete a repository everywhere with lager remove --remote ([c373e64](https://github.com/nikbrunner/lager/commit/c373e64be6f7715215cac4619eac7076d42629af))
* delete checkouts with only ignored files without --force ([c9d562e](https://github.com/nikbrunner/lager/commit/c9d562eda249fa91f72c04298753f0bf28175b03))
* discover provider repositories in the inventory with lager tui --remote ([0e8fb94](https://github.com/nikbrunner/lager/commit/0e8fb94ab0178cf6068195df2a6d9ccae146fb1b))
* drop the remote column from the inventory grid ([1743e1e](https://github.com/nikbrunner/lager/commit/1743e1ef34d1a4a417be6a8bcada6a05526bcec2))
* edit inventory text fields at a cursor ([06824f3](https://github.com/nikbrunner/lager/commit/06824f335965a0bdfcc50e8dea322230d7381e5c))
* fetch every remote before adding a worktree with --fetch ([ce53c48](https://github.com/nikbrunner/lager/commit/ce53c48877e94aeadb8674a4c6b1b29d32cc902f))
* filter the inventory by changes, owner, registration and session ([#34](https://github.com/nikbrunner/lager/issues/34)) ([f0709f4](https://github.com/nikbrunner/lager/commit/f0709f49032d3a16c4b6aeb16c9bb3e6a3166eb6))
* find and run any row action from a Ctrl+p palette ([351d227](https://github.com/nikbrunner/lager/commit/351d22776bd8ae1d79d0cbaf6eab82f634653f6b))
* give the branch its own column and move registration last ([897a29c](https://github.com/nikbrunner/lager/commit/897a29c9e89348c8c158f65729fe0816ba6705e7))
* group remote actions under r and publish from the inventory ([4c5c92e](https://github.com/nikbrunner/lager/commit/4c5c92e95aee43a70fd6e0901f46577f521bad53))
* keep provider catalogs between inventory runs ([24a28b7](https://github.com/nikbrunner/lager/commit/24a28b7dd2e68efb2a0c9330911cdc13f7178aed))
* keep the hidden count and the blocked outcome on screen ([3fd3921](https://github.com/nikbrunner/lager/commit/3fd3921807cb5f5a0f11da06934770b057b1ac23))
* keep the hint bar empty while a popup is open ([0a7579c](https://github.com/nikbrunner/lager/commit/0a7579c07051a368b616907c1a8e8f8bead61171))
* list a missing root as empty and record the 1.0 acceptance evidence ([90c91fe](https://github.com/nikbrunner/lager/commit/90c91fe37fe8d6cfedd6278808c2ebebef071253))
* list a repository's branches with lager worktree branches ([d93ed71](https://github.com/nikbrunner/lager/commit/d93ed71f3bc15ea3315c502d51128b095b3a34e2))
* list a wildcard's members, not the wildcard itself ([9fe18f8](https://github.com/nikbrunner/lager/commit/9fe18f8486127dd8f9b21d005af14098d3ce7849))
* list the actions without a key on one line in help ([dedfeb9](https://github.com/nikbrunner/lager/commit/dedfeb97647a5762b75a1418d7516096348180bb))
* list the mark actions in the footer while marks exist ([faa60db](https://github.com/nikbrunner/lager/commit/faa60db2a96d5588b73b29a6492280ec14dea40c))
* lock the inventory behind a progress popup while a batch runs ([8774d5f](https://github.com/nikbrunner/lager/commit/8774d5f369c47212f2373aab36d59033b705c365))
* manage a row's session from an s menu ([2662559](https://github.com/nikbrunner/lager/commit/2662559387a04b42110c1a620302f0b7ca8e729d))
* manage worktrees from the inventory with a popup on w ([edf9c86](https://github.com/nikbrunner/lager/commit/edf9c86fd2ea86c7befe16a7c0a88dd78a50b0bc))
* move the inventory's root keys to the one-level map ([a1e04d7](https://github.com/nikbrunner/lager/commit/a1e04d76726fc742da3ced8f5c5ae01313f2ba17))
* offer lager create's flags in the Create popup ([6e97a6b](https://github.com/nikbrunner/lager/commit/6e97a6bba93dc0a864bcf6eaa39aa23d9c4b36c3)), closes [#40](https://github.com/nikbrunner/lager/issues/40)
* open a checkout as a terminal session with lager session ([1f1c434](https://github.com/nikbrunner/lager/commit/1f1c434390a453fdd1719b8b9a51bd4d89ecfdea))
* open a repository's session from the inventory with s ([4c2b494](https://github.com/nikbrunner/lager/commit/4c2b4946ebfe6e02f892c6667e02af7758433f78))
* open and close sessions from the worktrees popup ([17af56e](https://github.com/nikbrunner/lager/commit/17af56e18a9b70a78936eff5dbdddb82296f275f))
* open Help with F1 as well as ? ([05a3f16](https://github.com/nikbrunner/lager/commit/05a3f169229c0d4125c7e68b109c36e93ad2fb6c))
* open lazygit for a repository from the inventory ([#33](https://github.com/nikbrunner/lager/issues/33)) ([fa2a88f](https://github.com/nikbrunner/lager/commit/fa2a88fd1d527c2d7508a9ddf027a9ca3b4ff8fe))
* open lazygit from the Delete popup's loss question ([77e46a3](https://github.com/nikbrunner/lager/commit/77e46a3305522b5bfa2cd37d41b017c94e9bf5f6))
* open or close a worktree's session with the worktree commands ([9f51a56](https://github.com/nikbrunner/lager/commit/9f51a562c935f37542aa5ab7f0a54e2aa6fa25b3))
* open the inventory from the checkouts the last run saw ([94eced4](https://github.com/nikbrunner/lager/commit/94eced4052b5bd2c98f97c3bc02104f626d334d7))
* pick a local or remote branch in the worktrees popup ([60fcad7](https://github.com/nikbrunner/lager/commit/60fcad709e59154a44b2af602cdfd460cc77f87b))
* pick the checkout for session open and close ([cafcec7](https://github.com/nikbrunner/lager/commit/cafcec7517d857efaab9ae7813f7e0fb97b3fd44))
* pick the owner from a list in the Create popup ([7479e00](https://github.com/nikbrunner/lager/commit/7479e00a415748f58097ea3277cfae210c305189))
* prefill Add from a remote candidate ([189fdc9](https://github.com/nikbrunner/lager/commit/189fdc976f2fbbc0060516ae160c8d10fbc44685))
* print the agent guide and install the skill with lager skill ([19a37bb](https://github.com/nikbrunner/lager/commit/19a37bbd8a6dcc9845473da1a5a4cf53353538e3))
* print the inventory rows with lager status ([2eafca2](https://github.com/nikbrunner/lager/commit/2eafca2f4be7780ce10c261ca14f8f49fcceef9d))
* publish a local repository with lager add --create --from ([f509dd2](https://github.com/nikbrunner/lager/commit/f509dd2d64ade3916380089af8b843dd930108f5))
* rank inventory search like fzf ([e0da1fa](https://github.com/nikbrunner/lager/commit/e0da1fae028c426175b9c49a5b5739ba1de487b7))
* register and unregister from the inventory ([2cc3ce0](https://github.com/nikbrunner/lager/commit/2cc3ce01ca77b0233cae42a40c1a55efd156e821))
* remove a checkout or worktree only when nothing is provably lost ([242a014](https://github.com/nikbrunner/lager/commit/242a014837e78c4f209ec6c81436303a573f67f3))
* remove checkouts from the inventory with confirmation and batches ([3577975](https://github.com/nikbrunner/lager/commit/35779758fdc8f405015b6ec4417c68980366df76))
* remove the action menu in favour of keys and the palette ([eb45258](https://github.com/nikbrunner/lager/commit/eb452582ca271374a98e4212503a8c38902a96ba))
* rename a GitHub repository with lager rename ([82a38f0](https://github.com/nikbrunner/lager/commit/82a38f00ac60f610a6114cdfacfbe94b8927d6cc))
* report a checkout that lager add finds already cloned ([5857a54](https://github.com/nikbrunner/lager/commit/5857a54f49cc4f2e61a495e281d28c60ed53420e))
* report ensure clone progress ([9a8461a](https://github.com/nikbrunner/lager/commit/9a8461a08efb521045b448a3ce0f0421170fe32d))
* run the GitHub actions from the inventory ([f752ae1](https://github.com/nikbrunner/lager/commit/f752ae14445bacd9d7aa505e57480c255db60a3e))
* show a missing repository without remote discovery ([ac50395](https://github.com/nikbrunner/lager/commit/ac503952e58d6aca714c2a5efe60cdb38c714d4e))
* show batch outcomes and quit choices without explanations ([706fe0b](https://github.com/nikbrunner/lager/commit/706fe0bb9ad458ca29e994a7e51c1b915d87474d))
* show each repository's remote state in five inventory columns ([7864d3b](https://github.com/nikbrunner/lager/commit/7864d3b294e2c824fb79f628716634b799097000))
* show inventory actions in the job popup ([27c858e](https://github.com/nikbrunner/lager/commit/27c858e0cd101e8edbe205aecbe27f4c43ae415e))
* show linked worktrees as rows below their repository ([44c6e3c](https://github.com/nikbrunner/lager/commit/44c6e3c18061067b3f4c2ecd8eab1311b55148d5))
* show marks as a tinted row with a gutter marker ([0b3d311](https://github.com/nikbrunner/lager/commit/0b3d311ce529ba76f31bb5d1e09918e5cc6d50b0))
* show only the problems in the Problems popup ([ef4c688](https://github.com/nikbrunner/lager/commit/ef4c6886e2b7f4d200789278a3c4a732b8f57c84))
* show only the repository facts in the Inspect popup ([8bea1aa](https://github.com/nikbrunner/lager/commit/8bea1aa43b62ca7bcc46307a4d12631c8418c3ca))
* show the add form and previews without explanations ([e4002b0](https://github.com/nikbrunner/lager/commit/e4002b07a6aca0c83a099d6b608365744193bb5f))
* show the GitHub popups without explanations ([f4f085f](https://github.com/nikbrunner/lager/commit/f4f085f9dd05865ba1d434a4270cce98c2b8cf19))
* show the menu entries without explanations ([2c13d18](https://github.com/nikbrunner/lager/commit/2c13d18d6e5938a891f33bc0aaaa0a87fbae4fbb))
* show the owner column and order rows by owner ([#31](https://github.com/nikbrunner/lager/issues/31)) ([b6334b3](https://github.com/nikbrunner/lager/commit/b6334b38a3b1a6b5a46fe25390df1f7b32cf7969))
* show the remote discovery menu without explanations ([c861a62](https://github.com/nikbrunner/lager/commit/c861a62544afa42fafcd6fa491a0a7947c02a27d))
* show the removal confirmation without explanations ([c437164](https://github.com/nikbrunner/lager/commit/c4371645e33dda23d9d2c2b577522629baa445d6))
* show the worktrees popup without explanations ([3f7f332](https://github.com/nikbrunner/lager/commit/3f7f332adbda36d388695aa6f0d2f71364c4132d))
* show worktrees and branches as tabs of one popup ([ca7dbbd](https://github.com/nikbrunner/lager/commit/ca7dbbd7e66c140e8b3f0fcd041108adad6184cf))
* show worktrees when filtering for open sessions or dirty rows ([20fb2c9](https://github.com/nikbrunner/lager/commit/20fb2c94abd0c5c7891eda66c5d71968d94261cf))
* start the interactive screen with lager tui ([3129202](https://github.com/nikbrunner/lager/commit/312920218f2d1c51fbb122f5a1ce740659134ec2))
* toggle a row's registration with R ([777ca95](https://github.com/nikbrunner/lager/commit/777ca95de55081fe24bac59bc854e3bfcb185207))
* toggle the dirty filter with Ctrl+d ([38a79dd](https://github.com/nikbrunner/lager/commit/38a79dd236e6bb6d0e1971fa8ac99339ec6aca65))
* yank a row's values from a y popup ([3dbb944](https://github.com/nikbrunner/lager/commit/3dbb9444313d6ec463452ee7ee213eb346d448c0))


### Bug Fixes

* clone typed IDs through the provider's SSH settings ([4a4fcfa](https://github.com/nikbrunner/lager/commit/4a4fcfa58220330b3c96896dc3a72fa8890dce1c))
* close open popups before a create starts its clone batch ([e3046b4](https://github.com/nikbrunner/lager/commit/e3046b4740a9e851462ef2cfefb8c7ffa9dc9281))
* confirm losses in a step of the Delete popup ([298eb1d](https://github.com/nikbrunner/lager/commit/298eb1de0131bf05b276faf4c5ce08959b82a87d))
* delete and rename only the exact GitHub name and read origin as written ([b31b032](https://github.com/nikbrunner/lager/commit/b31b032ed87c9f7049241403c157fd4538b9639a))
* enforce repository management safety contracts ([09ff5ba](https://github.com/nikbrunner/lager/commit/09ff5baed305412264cfb8a8cb4cbfdb1bbf03e7))
* fail without a terminal where a command would open a picker ([0df4907](https://github.com/nikbrunner/lager/commit/0df4907908cf3d4f20bd1ba99c52bf26dcfba850))
* give direct keys the palette's names and refusals ([d91db4c](https://github.com/nikbrunner/lager/commit/d91db4c741527d638039732647e22e6531a3ff32))
* hide the free-text fields in the Create popup ([9bc3e06](https://github.com/nikbrunner/lager/commit/9bc3e06502ec5dae06e6ad0b7785cc1376a7919a))
* keep credentials and unchecked data out of the inventory cache ([2e6b0ac](https://github.com/nikbrunner/lager/commit/2e6b0ac1cfbec8ea140d2c1232df8ff1e6c18581))
* keep removed checkouts out of the cache until the rescan ([e572fb9](https://github.com/nikbrunner/lager/commit/e572fb9576dda7371a43f3ee7d826a95f6ae071b))
* name gh's exit status when it fails without a message ([2148b9b](https://github.com/nikbrunner/lager/commit/2148b9b310db694fbef75a5d893b236865884ed9))
* name the worktrees popup after its active tab ([d4638e2](https://github.com/nikbrunner/lager/commit/d4638e2092b9c49839dcf78dc95bc2424e1ca60c))
* never take optional Git locks in read-only probes ([60ea4d8](https://github.com/nikbrunner/lager/commit/60ea4d83d1dda283f0a5cced184f7856d6e5c1fd))
* open the remove picker without inspecting every checkout ([63f0711](https://github.com/nikbrunner/lager/commit/63f0711ce2e4ec384d7f6eb25f719424de708016))
* open the session in the Rex app you work in ([6bd4764](https://github.com/nikbrunner/lager/commit/6bd47641f1f8bdfdeed1e570be9f2e70f69a57b3))
* refuse a lossy detached switch and recheck remote deletes ([075e205](https://github.com/nikbrunner/lager/commit/075e205adca393a8ebf693aaf830c816eef5d216))
* refuse Include archived while Remotes is off ([5a2f35a](https://github.com/nikbrunner/lager/commit/5a2f35a81c246d5c8e9c04c123ad28b65bd72712))
* reject popup bindings on a popup's fixed letters ([8c2d691](https://github.com/nikbrunner/lager/commit/8c2d6917de672d72b90d2f83ae3833319591d20e))
* report cloned repository location ([47b8c2a](https://github.com/nikbrunner/lager/commit/47b8c2a8a61f96ca9168c27bea0c24e44f4e67c5))
* report cloned repository location ([8b9df60](https://github.com/nikbrunner/lager/commit/8b9df60f54787cdd89dd723d69dc8c0321e1d388))
* report no losses for a repository without commits ([639d6ea](https://github.com/nikbrunner/lager/commit/639d6eacfe0abcb6f5159c5d569b24ce6004aafe))
* resolve remote picks and nested remote names unambiguously ([bdb7cc8](https://github.com/nikbrunner/lager/commit/bdb7cc85c65bd5a1d42e4a636f9e5423a7129277))
* resolve warehouse clippy warnings ([6c83c83](https://github.com/nikbrunner/lager/commit/6c83c83657c1f1722a5f300b053d528010eff138))
* restore the terminal first and stop background work within 2 s ([c47eb9f](https://github.com/nikbrunner/lager/commit/c47eb9f5a0dd024fc7b1e32950f2f027c4081e13))
* say registration, not declaration, in the inventory ([4657e46](https://github.com/nikbrunner/lager/commit/4657e466744db82b16beabc4293164fbd0e0f77b))
* select repositories for hook runs ([d39fd60](https://github.com/nikbrunner/lager/commit/d39fd603d35fadb5f43f466199cd66cbc37a17b7))
* send gh the template path lager checked ([efdda7b](https://github.com/nikbrunner/lager/commit/efdda7bf3753c6038cfe4e49431fc2bbd2378f56)), closes [#40](https://github.com/nikbrunner/lager/issues/40)
* show exact values whole and bring the docs in line with the binary ([b849eb4](https://github.com/nikbrunner/lager/commit/b849eb4ba94ebc5e28a1f9e7fdd31e17725c35ba))
* show the progress popup while a worktree is removed ([9ac6d0e](https://github.com/nikbrunner/lager/commit/9ac6d0e8144fc3ed9409130ab96b1404d0b248c8))
* untick Accept losing when Registration refreezes a delete ([cd612e5](https://github.com/nikbrunner/lager/commit/cd612e5fc072722dc51465d31671f8a832dfe18d))


### Performance Improvements

* build the inventory in linear time ([4c94544](https://github.com/nikbrunner/lager/commit/4c945447e134b2530a887e7cc6d52698c5516316))


### Continuous Integration

* add the release kit ([bcf5a3c](https://github.com/nikbrunner/lager/commit/bcf5a3c02ba93906ff66e8c1cbe66a9566185d4e))

## [0.1.1](https://github.com/nikbrunner/lager/compare/v0.1.0...v0.1.1) (2026-09-13)


### Bug Fixes

* remove invalid GitHub repository field ([9292c1c](https://github.com/nikbrunner/lager/commit/9292c1c704782b132ded30f1742a4eaee2a800e7))

## 0.1.0 (2026-09-13)


### Features

* create Lager CLI ([d7af42f](https://github.com/nikbrunner/lager/commit/d7af42f94bfe14d86a26c32dfb417685affa4b7a))


### Bug Fixes

* preserve early fzf cancellation ([1807aa2](https://github.com/nikbrunner/lager/commit/1807aa2633ecce4abff674812e89a62cca794b48))

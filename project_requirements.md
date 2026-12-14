# Four compatibility requirements:
- Mutter/gnome desktop apps ecosystem compatibility.
- Kwin/Kde desktop apps ecosystem compatibility.
- Compatible with both gtk and qt ecosystems.
- Fully backward compatible with x11 while working with latest wayland too.

# Must be modern but lightweight ui.

# Must support:
- flatpak
- appimage
- deb, rpm, pacman, aur and other distros packages too. (Need functionality similar to what this provides: https://github.com/Vanilla-OS/apx)
- tar packages


# Should have mac os type drag and drop support for app installs for every type of app install listed above.

# Must have a standard consistent path for all those app installs.

# Built in unistaller supprt too. should be simple again like mac os ui.


# Repos management for arch, aur, fedora, ubuntu etc , whatever repos we wanna add with popular repos add one click option(latest fetched from web) with edit option.

# Finally, searchable layout, with icons, fuzzy search, and toggle to show which sources the pacage is from, and default install button, which chooses the option with best network at that moment.

# Will implement all the above listed things one by one, implementing one feature at a time, fully testing and validating it, and then only move to next step.

## MOST IMPORTANT!!!
Must have some agent instructions/agent context file which MUST be constantly updating with important decisions and contexts, so that with new chat sessions, the llm understands important decisons, context and progress so far.
ALso must keep the project as lightweight as possible while trying to implement various features.



# PHASE 2 requirements
- available app updates shown.
- automatic/manual app updates handled, with clear separation of one format apps form other. Like flatpak chrome updating just flatpak chrome nd not other packaged chrome etc. Plan this smartly.
- advisory/lifecycle metadata: CVEs, EOL status, deprecation, or "this version is known-bad
- i wanna implement CLI commands too so that everything can be handled from terminal as well , focused on automation
- "open with" for supported formats, with good exception handling.

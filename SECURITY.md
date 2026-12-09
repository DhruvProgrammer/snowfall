# Security policy

Snowfall is a local desktop decoration. It does not capture the screen, does not
read other applications' content, has no network access and collects no data.
The only state it persists is `%APPDATA%\Snowfall\settings.json` and, if you
enable autostart, a `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value.

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

If you believe you found a security issue (for example a memory-safety bug, an
autostart path-injection vector, or anything that could affect other apps),
please **do not open a public issue**. Use GitHub's private vulnerability
reporting on the repository's Security tab, or contact the maintainer directly.

Include: affected version, Windows version, reproduction steps, and impact.
Reports are acknowledged as soon as possible.

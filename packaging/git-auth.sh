# Sourced by the release workflow before a git clone or push:
#
#     source packaging/git-auth.sh
#
# Hands git the token in $PUSH_TOKEN as an HTTP header, through environment
# variables that last only for the current step's shell. The token is never
# written to .git/config, a file, or a command line, and is masked in logs.

if [ -z "${PUSH_TOKEN:-}" ]; then
  echo "::error::No token to push with. Is the secret set? (README: One-time setup)"
  return 1
fi

_tui_clock_auth=$(printf 'x-access-token:%s' "$PUSH_TOKEN" | base64 | tr -d '\n')
# GitHub masks the raw secret in logs, but not this encoded form, so mask it too.
echo "::add-mask::${_tui_clock_auth}"
export GIT_CONFIG_COUNT=1
export GIT_CONFIG_KEY_0="http.https://github.com/.extraheader"
export GIT_CONFIG_VALUE_0="AUTHORIZATION: basic ${_tui_clock_auth}"
unset _tui_clock_auth

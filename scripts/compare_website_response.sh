# Sourced by the Pages workflow and its offline tests under Bash with pipefail.
matches_live() {
  local file="$1" body="$2"
  if cmp -s "$body" "$file"; then
    return 0
  fi
  case "$file" in
    dist/index.html|dist/guide/index.html)
      # Cloudflare consumes the opt-out comments while preserving the command.
      sed -E 's|(<code id="install-command">)<!--email_off-->(npx skills add [^<]*)<!--/email_off-->(</code>)|\1\2\3|' "$file" \
        | cmp -s "$body" -
      ;;
    *) return 1 ;;
  esac
}

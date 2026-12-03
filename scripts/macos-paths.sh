# Shared by the macOS installer and uninstaller. Resolve even a not-yet-created leaf.
normalize_path() {
  local raw="$1" parent leaf
  if [[ -d "$raw" ]]; then (cd -P -- "$raw" && pwd -P); return; fi
  if [[ -L "$raw" ]]; then echo "错误：路径含失效或非目录符号链接：$raw" >&2; return 1; fi
  parent="$(normalize_path "$(dirname "$raw")")" || return 1
  leaf="$(basename "$raw")"
  case "$leaf" in
    .) printf '%s\n' "$parent" ;;
    ..) dirname "$parent" ;;
    *) printf '%s/%s\n' "${parent%/}" "$leaf" ;;
  esac
}

is_managed_manifest() {
  local file="$1"
  [[ -f "$file" && ! -L "$file" ]] &&
    [[ "$(/usr/bin/plutil -extract managed_by raw -o - "$file" 2>/dev/null)" == talos-antigravity-workbench ]]
}

"""Helpers for removing credentials from connection URLs before logging them."""

import re
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

_URL_PATTERN = re.compile(r"(?P<url>[A-Za-z][A-Za-z0-9+.-]*://[^\s\"'<>]+)")
_QUERY_SECRET_KEYS = {"password", "passwd", "pwd", "pass", "token", "secret", "apikey", "api_key"}


def _mask_url(raw_url: str) -> str:
    try:
        parsed = urlsplit(raw_url)
    except ValueError:
        return re.sub(r"//[^/\s@]+@", "//***@", raw_url)

    has_userinfo = parsed.username is not None or parsed.password is not None
    if not has_userinfo and not parsed.query:
        return raw_url

    netloc = parsed.netloc
    if has_userinfo:
        host = parsed.hostname or ""
        if ":" in host and not host.startswith("["):
            host = f"[{host}]"
        try:
            port = parsed.port
        except ValueError:
            port = None
        masked_host = host
        if host and port is not None:
            masked_host = f"{host}:{port}"
        netloc = f"***@{masked_host}" if masked_host else "***"

    query = parsed.query
    if query:
        pairs = parse_qsl(query, keep_blank_values=True)
        redacted = False
        masked_pairs = []
        for key, value in pairs:
            if key.lower() in _QUERY_SECRET_KEYS:
                masked_pairs.append((key, "***"))
                redacted = True
            else:
                masked_pairs.append((key, value))
        if redacted:
            query = urlencode(masked_pairs, doseq=True)

    return urlunsplit((parsed.scheme, netloc, parsed.path, query, parsed.fragment))


def mask_url_credentials(value: object) -> str:
    """Return *value* with credentials masked in any embedded URLs."""
    text = value if isinstance(value, str) else str(value)
    return _URL_PATTERN.sub(lambda match: _mask_url(match.group("url")), text)

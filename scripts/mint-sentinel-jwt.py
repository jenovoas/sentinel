#!/usr/bin/env python3
"""Mint a short-lived HS256 JWT for Sentinel test/pentest sessions.

The token is signed with SENTINEL_JWT_SECRET (environment or repo .env) and
printed to stdout. It is a testing credential: never log it or commit it.
"""

import argparse
import base64
import hashlib
import hmac
import json
import os
import time
import uuid
from pathlib import Path


def b64url(value: bytes) -> str:
    return base64.urlsafe_b64encode(value).rstrip(b"=").decode("ascii")


def load_secret() -> str:
    secret = os.getenv("SENTINEL_JWT_SECRET") or os.getenv("SECRET_KEY")
    if secret:
        return secret
    env_path = Path(__file__).resolve().parent.parent / ".env"
    if env_path.exists():
        for line in env_path.read_text(encoding="utf-8").splitlines():
            if line.startswith("SENTINEL_JWT_SECRET="):
                return line.split("=", 1)[1].strip()
    raise SystemExit("SENTINEL_JWT_SECRET no definido (entorno o .env)")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sub", default=str(uuid.uuid4()))
    parser.add_argument("--tenant-id", default=str(uuid.uuid4()))
    parser.add_argument("--role", default="admin", choices=["admin", "member", "viewer"])
    parser.add_argument("--superuser", action="store_true")
    parser.add_argument("--ttl", type=int, default=300, help="segundos (máx. 600)")
    parser.add_argument("--issuer", default=os.getenv("JWT_ISSUER", "sentinel-auth"))
    parser.add_argument("--audience", default=os.getenv("JWT_AUDIENCE", "sentinel-cortex"))
    args = parser.parse_args()

    if not 1 <= args.ttl <= 600:
        raise SystemExit("--ttl debe estar entre 1 y 600 segundos")
    secret = load_secret()
    if len(secret.encode("utf-8")) < 32:
        raise SystemExit("SENTINEL_JWT_SECRET debe tener al menos 32 bytes")

    now = int(time.time())
    header = {"alg": "HS256", "typ": "JWT"}
    claims = {
        "sub": args.sub,
        "tenant_id": args.tenant_id,
        "role": args.role,
        "is_superuser": args.superuser,
        "iss": args.issuer,
        "aud": args.audience,
        "iat": now,
        "exp": now + args.ttl,
    }
    signing_input = f"{b64url(json.dumps(header, separators=(',', ':')).encode())}." \
                    f"{b64url(json.dumps(claims, separators=(',', ':')).encode())}"
    signature = hmac.new(secret.encode("utf-8"), signing_input.encode("ascii"), hashlib.sha256).digest()
    print(f"{signing_input}.{b64url(signature)}")


if __name__ == "__main__":
    main()

import os
import secrets

# Test-only configuration; production values must be supplied by the runtime environment.
os.environ.setdefault("DATABASE_URL", "postgresql+asyncpg://localhost:5432/sentinel_test")
os.environ.setdefault("SECRET_KEY", secrets.token_hex(32))
os.environ.setdefault("INTERNAL_TELEMETRY_TOKEN", secrets.token_hex(32))

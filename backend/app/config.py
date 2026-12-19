"""
Configuration module for Sentinel application.

This module manages all application settings loaded from environment variables.
It provides a centralized place for configuration management with sensible defaults.

Environment Variables:
    - DATABASE_URL: PostgreSQL connection string
    - REDIS_URL: Redis connection string
    - SECRET_KEY: JWT signing key (change in production!)
    - FASTAPI_ENV: Environment (development/production)
    - LOG_LEVEL: Logging level (DEBUG/INFO/WARNING/ERROR)
    - ALLOWED_ORIGINS: CORS allowed origins (comma-separated)
"""

from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
from pydantic_settings import BaseSettings
import os
from typing import List


class Settings(BaseSettings):
    """
    Application configuration loaded from environment variables.
    
    All settings have sensible defaults for development. In production,
    ensure critical values like SECRET_KEY are properly set via environment.
    """
    
    # ============================================================================
    # DATABASE CONFIGURATION
    # ============================================================================
    database_url: str = os.getenv(
        "DATABASE_URL", 
        "postgresql+asyncpg://sentinel:sentinel_trust@localhost:5432/sentinel_core"
    )
    """PostgreSQL connection string for the application database."""
    
    # ============================================================================
    # CACHE CONFIGURATION
    # ============================================================================
    redis_url: str = os.getenv("REDIS_URL", "redis://localhost:6379/0")
    """Redis connection string for caching and session management."""
    
    # ============================================================================
    # APPLICATION METADATA
    # ============================================================================
    app_name: str = os.getenv("APP_NAME", "Sentinel")
    """Application name displayed in API documentation."""
    
    app_version: str = os.getenv("APP_VERSION", "1.S60(0, 0, 0)")
    """Application version for API versioning and documentation."""
    
    environment: str = os.getenv("FASTAPI_ENV", "development")
    """Deployment environment (development/production)."""
    
    debug: bool = environment == "development"
    """Enable debug mode in development environment."""
    
    # ============================================================================
    # SECURITY CONFIGURATION
    # ============================================================================
    # ============================================================================
    # SECURITY CONFIGURATION
    # ============================================================================
    human_in_the_loop_required: bool = True
    """
    If True, destructive actions proposed by AI require manual confirmation.
    Mitigation for 'Adversarial Reward-Hacking' where AI might be tricked 
    into lowering security defenses.
    """

    secret_key: str = os.getenv(
        "SECRET_KEY", 
        "your-secret-key-change-in-production-min-32-chars-xyz123"
    )

    ldap_url: str = os.getenv("LDAP_URL", "")
    ldap_base_dn: str = os.getenv("LDAP_BASE_DN", "")
    ldap_tls_ca_file: str = os.getenv("LDAP_TLS_CA_FILE", "")
    ldap_tls_servername: str = os.getenv("LDAP_TLS_SERVERNAME", "")
    sentinel_admin_group_dn: str = os.getenv("SENTINEL_ADMIN_GROUP_DN", "")
    local_auth_enabled: bool = os.getenv("LOCAL_AUTH_ENABLED", "false").casefold() == "true"
    db_schema_managed_by_migrations: bool = (
        os.getenv("DB_SCHEMA_MANAGED_BY_MIGRATIONS", "false").casefold() == "true"
    )
    
    def __init__(self, **data):
        super().__init__(**data)
        self._validate_security()

    def _validate_security(self):
        """Perform startup security checks."""
        # Check for weak SECRET_KEY in production
        default_key = "your-secret-key-change-in-production-min-32-chars-xyz123"
        default_telemetry_token = "sentinel-internal-ebpf-key-2025"
        if self.environment in {"production", "staging"}:
            if self.local_auth_enabled:
                raise ValueError("Local password authentication is restricted to non-production environments.")
            if self.secret_key == default_key:
                raise ValueError(
                    "❌ CRITICAL SECURITY ERROR: Default SECRET_KEY detected in production! "
                    "You MUST set a secure SECRET_KEY environment variable."
                )
            if len(self.secret_key) < 32:
                 raise ValueError("❌ SECURITY ERROR: SECRET_KEY is too short (min 32 chars).")
            if self.internal_telemetry_token == default_telemetry_token:
                raise ValueError(
                    "❌ SECURITY ERROR: Default INTERNAL_TELEMETRY_TOKEN detected; "
                    "set a unique secret in the environment."
                )
    """
    JWT signing key for token generation.
    
    WARNING: Change this in production to a secure random string!
    Use: openssl rand -hex 32
    """
    
    algorithm: str = os.getenv("ALGORITHM", "HS256")
    """JWT algorithm for token signing."""

    jwt_issuer: str = os.getenv("JWT_ISSUER", "sentinel-auth")
    jwt_audience: str = os.getenv("JWT_AUDIENCE", "sentinel-cortex")
    
    access_token_expire_minutes: int = int(
        os.getenv("ACCESS_TOKEN_EXPIRE_MINUTES", "30")
    )
    """JWT access token expiration time in minutes."""
    
    refresh_token_expire_days: int = int(
        os.getenv("REFRESH_TOKEN_EXPIRE_DAYS", "7")
    )
    """Refresh token expiration time in days."""
    
    # ============================================================================
    # ASYNC TASK CONFIGURATION (CELERY)
    # ============================================================================
    celery_broker_url: str = os.getenv(
        "CELERY_BROKER_URL", 
        "redis://localhost:6379/0"
    )
    """Redis URL for Celery message broker."""
    
    celery_result_backend: str = os.getenv(
        "CELERY_RESULT_BACKEND", 
        "redis://localhost:6379/1"
    )
    """Redis URL for storing Celery task results."""
    
    # ============================================================================
    # LOGGING CONFIGURATION
    # ============================================================================
    log_level: str = os.getenv("LOG_LEVEL", "INFO")
    """Logging level (DEBUG/INFO/WARNING/ERROR/CRITICAL)."""
    
    # ============================================================================
    # TELEMETRY CONFIGURATION
    # ============================================================================
    internal_telemetry_token: str = os.getenv(
        "INTERNAL_TELEMETRY_TOKEN", 
        "sentinel-internal-ebpf-key-2025"
    )
    """Secret token for validating telemetry source (Guardian Alpha)."""
    
    class Config:
        """Pydantic configuration for Settings."""
        env_file = ".env"
        case_sensitive = False
        extra = "ignore"


# Global settings instance (singleton pattern)
_settings: Settings | None = None


def get_settings() -> Settings:
    """
    Get or create the global settings instance.
    
    Uses singleton pattern to ensure settings are loaded only once
    at application startup. Subsequent calls return the cached instance.
    
    Returns:
        Settings: Application settings instance
        
    Example:
        >>> settings = get_settings()
        >>> db_url = settings.database_url
    """
    global _settings
    if _settings is None:
        _settings = Settings()
    return _settings


def get_allowed_origins() -> List[str]:
    """
    Parse CORS allowed origins from environment variable.
    
    The ALLOWED_ORIGINS environment variable should be a comma-separated
    string of URLs. This function parses it into a list suitable for
    FastAPI's CORSMiddleware.
    
    Returns:
        List[str]: List of allowed CORS origins
        
    Example:
        Environment: ALLOWED_ORIGINS=http://localhost:3000,http://localhost:8000
        Returns: ["http://localhost:3000", "http://localhost:8000"]
    """
    origins_str = os.getenv(
        "ALLOWED_ORIGINS",
        "http://localhost:3000,http://localhost:8000,http://frontend:3000"
    )
    # Strip whitespace from each origin for robustness
    return [origin.strip() for origin in origins_str.split(",")]

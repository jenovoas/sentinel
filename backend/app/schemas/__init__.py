from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
from pydantic import BaseModel, EmailStr, Field
from typing import Optional
from datetime import datetime
from uuid import UUID

from .auth import Token, TokenData
from .users import (
    Organization,
    OrganizationCreate,
    OrganizationUpdate,
    User,
    UserCreate as UserCreateNew,
    UserUpdate as UserUpdateNew,
    UserWithOrganization
)

# Legacy Tenant Schemas (for backward compatibility)
class TenantCreate(BaseModel):
    name: str = Field(..., min_length=3, max_length=255)
    slug: str = Field(..., min_length=3, max_length=100)


class TenantUpdate(BaseModel):
    name: Optional[str] = Field(None, min_length=3, max_length=255)
    slug: Optional[str] = Field(None, min_length=3, max_length=100)
    is_active: Optional[bool] = None


class TenantResponse(BaseModel):
    id: UUID
    name: str
    slug: str
    is_active: bool
    # Legacy tenant rows can predate timestamp defaults and carry NULLs.
    created_at: Optional[datetime] = None
    updated_at: Optional[datetime] = None

    class Config:
        from_attributes = True

# Human credentials are provisioned in AD; these schemas only manage tenant
# authorization/profile mappings in the application database.
UserCreate = UserCreateNew
UserUpdate = UserUpdateNew


class UserResponse(BaseModel):
    id: UUID
    email: str
    username: str
    is_active: bool
    is_superuser: bool
    tenant_id: UUID
    created_at: datetime
    updated_at: Optional[datetime]

    class Config:
        from_attributes = True

# Health Check Schema
class HealthResponse(BaseModel):
    status: str
    version: str
    environment: str
    database: bool
    redis: bool
    celery: bool


from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
from fastapi import APIRouter, Depends

from app.security.auth import get_current_user
from app.services.monitoring import get_dashboard_snapshot

router = APIRouter(
    prefix="/api/v1/dashboard",
    tags=["dashboard"],
    dependencies=[Depends(get_current_user)],
)


@router.get("/status")
async def dashboard_status():
    """Return database/system snapshot and suggestions."""
    return await get_dashboard_snapshot()

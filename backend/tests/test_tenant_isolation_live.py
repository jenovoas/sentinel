"""Live PostgreSQL/API tenant isolation check for the isolated Compose project."""

from __future__ import annotations

import os
import secrets
from uuid import uuid4

import httpx
import psycopg
import pytest
from sqlalchemy import create_engine
from sqlalchemy.orm import Session

from app.auth_utils import get_password_hash
from app.models.incident import Incident, IncidentAuditLog
from app.models.organization import Organization
from app.models.tenant import Tenant
from app.models.user import User, UserRole


@pytest.mark.skipif(
    not all(
        os.getenv(name)
        for name in (
            "TEST_ADMIN_DATABASE_URL",
            "TEST_APP_DATABASE_URL",
            "TEST_API_BASE_URL",
        )
    ),
    reason="requires the isolated PostgreSQL role and live API",
)
def test_login_and_incident_isolation_across_two_tenants() -> None:
    admin_url = os.environ["TEST_ADMIN_DATABASE_URL"]
    app_url = os.environ["TEST_APP_DATABASE_URL"]
    api_url = os.environ["TEST_API_BASE_URL"].rstrip("/")
    engine = create_engine(admin_url)
    suffix = uuid4().hex
    tenant_ids = [uuid4(), uuid4()]
    organizations = [
        Organization(id=tenant_ids[index], name=f"Isolation {index} {suffix}", slug=f"isolation-{index}-{suffix}")
        for index in range(2)
    ]
    tenants = [
        Tenant(id=tenant_ids[index], name=organizations[index].name, slug=organizations[index].slug, is_active=True)
        for index in range(2)
    ]
    passwords = [secrets.token_urlsafe(32) for _ in range(2)]
    users = [
        User(
            id=uuid4(),
            organization_id=tenant_ids[index],
            tenant_id=tenant_ids[index],
            email=f"operator-{index}-{suffix}@example.invalid",
            username=f"operator-{index}-{suffix}",
            password_hash=get_password_hash(passwords[index]),
            first_name="Isolation",
            last_name=f"Operator {index}",
            role=UserRole.ADMIN,
            is_superuser=False,
            is_active=True,
        )
        for index in range(2)
    ]
    user_ids = [user.id for user in users]
    incident_ids: list[int] = []

    try:
        with Session(engine, expire_on_commit=False) as session:
            session.add_all([*organizations, *tenants, *users])
            session.commit()

        with httpx.Client(timeout=20) as client:
            tokens = []
            for index in range(2):
                response = client.post(
                    f"{api_url}/api/v1/auth/login",
                    data={
                        "username": users[index].email,
                        "password": passwords[index],
                        "organization_slug": organizations[index].slug,
                    },
                )
                assert response.status_code == 200
                tokens.append(response.json()["access_token"])

            for index in range(2):
                response = client.post(
                    f"{api_url}/api/v1/incidents",
                    headers={"Authorization": f"Bearer {tokens[index]}"},
                    json={
                        "title": f"Tenant {index} isolation {suffix}",
                        "description": f"Isolation test record for tenant {index}.",
                        "category": "security",
                        "impact": "high",
                        "urgency": "high",
                    },
                )
                assert response.status_code == 201
                incident_ids.append(response.json()["id"])

            for index in range(2):
                headers = {"Authorization": f"Bearer {tokens[index]}"}
                own = client.get(f"{api_url}/api/v1/incidents/{incident_ids[index]}", headers=headers)
                foreign = client.get(f"{api_url}/api/v1/incidents/{incident_ids[1 - index]}", headers=headers)
                listing = client.get(f"{api_url}/api/v1/incidents", headers=headers)
                statistics = client.get(f"{api_url}/api/v1/incidents/stats", headers=headers)
                assert own.status_code == 200
                assert foreign.status_code == 404
                assert listing.status_code == 200
                assert listing.json()["total"] == 1
                assert statistics.status_code == 200
                assert statistics.json()["total_incidents"] == 1

        with psycopg.connect(app_url) as connection:
            role_flags = connection.execute(
                "SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user"
            ).fetchone()
            assert role_flags == (False, False)
            connection.commit()

            forced_tables = connection.execute(
                """SELECT relname, pg_get_userbyid(relowner), relrowsecurity, relforcerowsecurity
                   FROM pg_class c
                   JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE n.nspname = 'public'
                     AND relname IN ('users', 'audit_logs', 'incidents',
                                     'incident_audit_logs', 'incident_attachments')
                   ORDER BY relname"""
            ).fetchall()
            assert {row[0] for row in forced_tables} == {
                "users", "audit_logs", "incidents", "incident_audit_logs", "incident_attachments"
            }
            assert all(
                    row[1] != "sentinel_app" and row[2:] == (True, True)
                for row in forced_tables
            )
            connection.commit()

            with connection.transaction():
                without_tenant = connection.execute(
                    "SELECT id FROM public.incidents WHERE id = ANY(%s)",
                    (incident_ids,),
                ).fetchall()
                assert without_tenant == []

            for index in range(2):
                with connection.transaction():
                    connection.execute(
                        "SELECT set_config('app.current_tenant_id', %s, true)",
                        (str(tenant_ids[index]),),
                    )
                    visible = connection.execute(
                        "SELECT id FROM public.incidents WHERE id = ANY(%s)",
                        (incident_ids,),
                    ).fetchall()
                    assert {row[0] for row in visible} == {incident_ids[index]}
                    hidden_update = connection.execute(
                        "UPDATE public.incidents SET title = 'cross-tenant-write' WHERE id = %s",
                        (incident_ids[1 - index],),
                    )
                    assert hidden_update.rowcount == 0

    finally:
        with Session(engine, expire_on_commit=False) as session:
            if incident_ids:
                session.execute(
                    IncidentAuditLog.__table__.delete().where(
                        IncidentAuditLog.incident_id.in_(incident_ids)
                    )
                )
                session.execute(
                    Incident.__table__.delete().where(Incident.id.in_(incident_ids))
                )
            session.execute(User.__table__.delete().where(User.id.in_(user_ids)))
            session.execute(Tenant.__table__.delete().where(Tenant.id.in_(tenant_ids)))
            session.execute(Organization.__table__.delete().where(Organization.id.in_(tenant_ids)))
            session.commit()
        engine.dispose()

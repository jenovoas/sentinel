mock_provider "docker" {}

run "plans_tenant_compute_without_docker_connection" {
  command = plan

  variables {
    tenant_id                    = "pin224-fixture"
    request_id                   = "pin224-fixture-request"
    operation_id                 = "123e4567-e89b-42d3-a456-426614174000"
    image_digest                 = "docker.io/library/alpine@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    storage_path                 = "/tmp/pin224-fixture"
    disk_limit_bytes             = 4294967296
    min_host_free_bytes          = 1073741824
    cpu_limit                    = 2
    memory_limit_mb              = 512
    tmpfs_limit_mb               = 64
    pilot_identity_authorized    = true
    guacamole_acl_verified       = true
    remote_backend_lock_verified = true
    capacity_approved            = true
    storage_preflight_verified   = true
    storage_filesystem_bytes     = 2147483648
    storage_host_free_bytes      = 2147483648
  }

  assert {
    condition     = output.tenant_id == "pin224-fixture"
    error_message = "The tenant identifier must pass through the module output."
  }

  assert {
    condition     = output.storage_preflight.verified && output.storage_preflight.filesystem_bytes == 2147483648
    error_message = "The approved local storage preflight must be preserved in the module output."
  }
}

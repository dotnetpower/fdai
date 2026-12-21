mock_provider "azurerm" {}

variables {
  name                = "vnet-fdai-test-krc"
  location            = "koreacentral"
  resource_group_name = "rg-fdai-test-krc"
}

run "default_slash_24_aca_layout" {
  command = plan

  assert {
    condition = (
      azurerm_virtual_network.primary.name == "vnet-fdai-test-krc" &&
      tolist(azurerm_virtual_network.primary.address_space) == tolist(["10.60.0.0/24"]) &&
      tolist(azurerm_subnet.pe.address_prefixes) == tolist(["10.60.0.0/26"]) &&
      tolist(azurerm_subnet.infra.address_prefixes) == tolist(["10.60.0.64/26"]) &&
      tolist(azurerm_subnet.postgres.address_prefixes) == tolist(["10.60.0.128/27"]) &&
      length(azurerm_subnet.aks) == 0
    )
    error_message = "Default /24 ACA layout must fit cleanly inside 10.60.0.0/24."
  }
}

run "default_slash_24_aks_single_cidr_layout" {
  command = plan

  variables {
    name              = "vnet-custom-aks"
    address_space     = "172.29.0.0/24"
    enable_aks_subnet = true
  }

  assert {
    condition = (
      azurerm_virtual_network.primary.name == "vnet-custom-aks" &&
      tolist(azurerm_virtual_network.primary.address_space) == tolist(["172.29.0.0/24"]) &&
      tolist(azurerm_subnet.pe.address_prefixes) == tolist(["172.29.0.0/26"]) &&
      tolist(azurerm_subnet.infra.address_prefixes) == tolist(["172.29.0.64/26"]) &&
      tolist(azurerm_subnet.postgres.address_prefixes) == tolist(["172.29.0.128/27"]) &&
      tolist(azurerm_subnet.aks_api_server[0].address_prefixes) == tolist(["172.29.0.160/28"]) &&
      tolist(azurerm_subnet.aks[0].address_prefixes) == tolist(["172.29.0.192/26"])
    )
    error_message = "AKS with default null aks_address_space must keep all subnets inside the single custom /24 CIDR."
  }
}

run "roomy_slash_22_preserves_legacy_layout" {
  command = plan

  variables {
    address_space = "10.60.0.0/22"
  }

  assert {
    condition = (
      tolist(azurerm_virtual_network.primary.address_space) == tolist(["10.60.0.0/22"]) &&
      tolist(azurerm_subnet.pe.address_prefixes) == tolist(["10.60.0.0/24"]) &&
      tolist(azurerm_subnet.postgres.address_prefixes) == tolist(["10.60.1.0/24"]) &&
      tolist(azurerm_subnet.infra.address_prefixes) == tolist(["10.60.2.0/23"])
    )
    error_message = "Roomy /22 without in-CIDR AKS must preserve legacy pe/postgres/infra layout."
  }
}

run "reject_public_cidr" {
  command = plan

  variables {
    address_space = "8.8.8.0/24"
  }

  expect_failures = [var.address_space]
}

run "reject_non_canonical_host_bits" {
  command = plan

  variables {
    address_space = "10.60.0.1/24"
  }

  expect_failures = [var.address_space]
}

run "reject_smaller_than_slash_24" {
  command = plan

  variables {
    address_space = "10.60.0.0/25"
  }

  expect_failures = [var.address_space]
}

run "custom_enterprise_subnet_names" {
  command = plan

  variables {
    name                       = "acme-fdai-vnet"
    address_space              = "172.29.0.0/24"
    enable_aks_subnet          = true
    pe_subnet_name             = "acme-fdai-sbn-pe-pri"
    infra_subnet_name          = "acme-fdai-sbn-app-pri"
    postgres_subnet_name       = "acme-fdai-sbn-db-pri"
    aks_subnet_name            = "acme-fdai-sbn-aks-pri"
    aks_api_server_subnet_name = "acme-fdai-sbn-aksapi-pri"
  }

  assert {
    condition = (
      azurerm_virtual_network.primary.name == "acme-fdai-vnet" &&
      azurerm_subnet.pe.name == "acme-fdai-sbn-pe-pri" &&
      azurerm_subnet.infra.name == "acme-fdai-sbn-app-pri" &&
      azurerm_subnet.postgres.name == "acme-fdai-sbn-db-pri" &&
      azurerm_subnet.aks[0].name == "acme-fdai-sbn-aks-pri" &&
      azurerm_subnet.aks_api_server[0].name == "acme-fdai-sbn-aksapi-pri"
    )
    error_message = "Custom enterprise VNet and subnet names must propagate cleanly to Azure resources."
  }
}

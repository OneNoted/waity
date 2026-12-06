locals {
  kubeconfig_path = abspath("${path.module}/.kube/config")
  chart_registry  = "oci://ghcr.io/controlplaneio-fluxcd/charts"
}

resource "kind_cluster" "this" {
  name            = var.cluster_name
  node_image      = var.node_image
  wait_for_ready  = true
  kubeconfig_path = local.kubeconfig_path

  kind_config {
    kind        = "Cluster"
    api_version = "kind.x-k8s.io/v1alpha4"

    node {
      role = "control-plane"

      extra_port_mappings {
        container_port = var.node_port
        host_port      = var.host_port
        listen_address = "127.0.0.1"
        protocol       = "TCP"
      }
    }
  }
}

provider "helm" {
  kubernetes = {
    host                   = kind_cluster.this.endpoint
    cluster_ca_certificate = kind_cluster.this.cluster_ca_certificate
    client_certificate     = kind_cluster.this.client_certificate
    client_key             = kind_cluster.this.client_key
  }
}

resource "helm_release" "flux_operator" {
  name             = "flux-operator"
  namespace        = "flux-system"
  create_namespace = true
  repository       = local.chart_registry
  chart            = "flux-operator"
  version          = var.flux_operator_chart_version
}

resource "helm_release" "flux_instance" {
  name       = "flux"
  namespace  = helm_release.flux_operator.namespace
  repository = local.chart_registry
  chart      = "flux-instance"
  version    = var.flux_operator_chart_version

  values = [yamlencode({
    instance = {
      distribution = { version = var.flux_version }
      components   = ["source-controller", "kustomize-controller", "helm-controller", "notification-controller"]
      cluster      = { type = "kubernetes" }
      sync = {
        kind     = "GitRepository"
        url      = var.git_repository
        ref      = "refs/heads/${var.git_branch}"
        path     = var.sync_path
        interval = "1m"
      }
    }
  })]
}

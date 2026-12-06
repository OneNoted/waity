variable "cluster_name" {
  type    = string
  default = "waity"
}

variable "node_image" {
  description = "kindest/node image, digest-pinned (see the kind release notes for the matching digests)."
  type        = string
  default     = "kindest/node:v1.36.4@sha256:099e049362a1526b2db71494e1947aae99bd16290d7c895f2b7ea312e3cbfaed"
}

variable "node_port" {
  description = "NodePort of the waity Service in the local overlay."
  type        = number
  default     = 30565
}

variable "host_port" {
  description = "Port on 127.0.0.1 that forwards to node_port."
  type        = number
  default     = 25565
}

variable "git_repository" {
  type    = string
  default = "https://github.com/OneNoted/waity.git"
}

variable "git_branch" {
  type    = string
  default = "rust-rewrite"
}

variable "sync_path" {
  description = "Kustomize overlay Flux reconciles."
  type        = string
  default     = "deploy/k8s/overlays/local"
}

variable "flux_version" {
  description = "Flux distribution version constraint understood by the Flux Operator."
  type        = string
  default     = "2.x"
}

variable "flux_operator_chart_version" {
  description = "Version of both the flux-operator and flux-instance charts (released in lockstep)."
  type        = string
  default     = "0.64.0"
}

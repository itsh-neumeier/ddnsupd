package main

// Dedicated DynDNS2 operations reuse the verified Hetzner adapter. Never
// replace ambiguous multi-value RRSets or introduce a second provider SDK.
import (
	"context"
	"net/http"
)

type ProxyRequest struct {
	Token    string `json:"token"`
	ZoneID   string `json:"zone_id"`
	ZoneName string `json:"zone_name"`
	Name     string `json:"name"`
	Type     string `json:"record_type"`
	Value    string `json:"value"`
}

func proxyUpdate(ctx context.Context, client *http.Client, p ProxyRequest) (Result, error) {
	in := Request{Provider: "hetznercloud", Token: p.Token, ZoneID: p.ZoneID, ZoneName: p.ZoneName, Name: p.Name, Type: p.Type, Desired: p.Value}
	if err := validate(in); err != nil {
		return Result{}, err
	}
	// Dynamic clients may create missing records, but secondary zones cannot
	// accept writes. The normal adapter still performs every origin check.
	in.CreateMissing = true
	if err := checkZone(ctx, client, in); err != nil {
		return Result{}, err
	}
	in.CreateMissing = false
	result, err := reconcileHetzner(ctx, client, in)
	if err != nil && errorCode(err).Code == "not_found" {
		in.CreateMissing = true
		return reconcileHetzner(ctx, client, in)
	}
	return result, err
}

-- Register the object and link types written by the observation campaign Service Health source.
-- Without these rows the foreign keys on ontology_resource and ontology_link reject every write.
INSERT INTO ontology_object_type (name, version, key_field, properties, description)
VALUES ('ServiceHealthEvent', '1.0.0', 'id', '{}'::jsonb, 'Azure Service Health event observed for a subscription scope.')
ON CONFLICT (name) DO NOTHING;

INSERT INTO ontology_link_type (name, version, from_type, to_type, cardinality, description)
VALUES ('affects_scope', '1.0.0', 'ServiceHealthEvent', 'Resource', 'many_to_many', 'A Service Health event observed for the scope of this resource.')
ON CONFLICT (name) DO NOTHING;
